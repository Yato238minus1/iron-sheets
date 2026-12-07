use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use crate::doc::Good;
use crate::math::MathJob;
use crate::{
    Action, CachedPage, Diagnostic, DocSnapshot, FONT_WAIT, Inner, MATH_BATCH, MathEntry,
    MathImage, PageImage, PageKey, doc, export, math, panic_message,
};

pub(crate) fn math_worker(inner: Arc<Inner>) {
    loop {
        let batch: Vec<(u64, MathJob)> = {
            let mut q = inner.math.lock();
            loop {
                if inner.shutdown.load(Ordering::SeqCst) {
                    return;
                }
                if !q.queue.is_empty() {
                    break;
                }
                inner.cv_math.wait(&mut q);
            }
            let mut batch = Vec::new();
            while batch.len() < MATH_BATCH
                && let Some(item) = q.queue.pop_back()
            {
                batch.push(item);
            }
            batch
        };
        let shared = inner.shared();
        let results: Vec<Result<MathImage, String>> = if batch.len() == 1 {
            vec![math::render_one(&shared, &batch[0].1, batch[0].0)]
        } else {
            let jobs: Vec<(MathJob, u64)> = batch.iter().map(|(k, j)| (j.clone(), *k)).collect();
            math::render_batch(&shared, &jobs)
        };
        {
            let mut q = inner.math.lock();
            for ((key, _), result) in batch.iter().zip(results) {
                q.pending.remove(key);
                match result {
                    Ok(img) => {
                        let size = img.rgba.len() + 128;
                        q.cache.insert(*key, MathEntry::Ready(Arc::new(img)), size);
                    }
                    Err(msg) => {
                        let size = msg.len() + 128;
                        q.cache.insert(*key, MathEntry::Error(msg.into()), size);
                    }
                }
            }
        }
        inner.evict_cache(64 / MATH_BATCH.max(1), 20);
        inner.notify();
    }
}

pub(crate) fn compile_worker(inner: Arc<Inner>) {
    inner.wait_fonts(FONT_WAIT);
    loop {
        let (id, instance, input, files, mut main_source, epoch) = {
            let mut docs = inner.docs.lock();
            loop {
                if inner.shutdown.load(Ordering::SeqCst) {
                    return;
                }
                let next = docs
                    .map
                    .iter()
                    .filter(|(_, e)| e.pending.is_some() && !e.compiling)
                    .min_by_key(|(_, e)| e.pending.as_ref().map(|p| p.0))
                    .map(|(id, _)| *id);
                if let Some(id) = next
                    && let Some(entry) = docs.map.get_mut(&id)
                    && let Some((_, input)) = entry.pending.take()
                {
                    entry.compiling = true;
                    entry.epoch += 1;
                    entry.fonts_gen = inner.shared.get().map_or(0, |s| s.fonts().generation);
                    break (
                        id,
                        entry.instance,
                        input,
                        entry.files.clone(),
                        entry.main_source.take(),
                        entry.epoch,
                    );
                }
                inner.cv_compile.wait(&mut docs);
            }
        };

        let shared = inner.shared();
        let started = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| {
            doc::compile(&shared, &input, files, &mut main_source, epoch)
        }));
        let compile_ms = started.elapsed().as_secs_f32() * 1000.0;
        comemo::evict(10);

        let mut docs = inner.docs.lock();
        let docs = &mut *docs;
        let new_generation = docs.generation + 1;
        let Some(entry) = docs.map.get_mut(&id).filter(|e| e.instance == instance) else {
            continue;
        };
        entry.compiling = false;
        entry.main_source = main_source;
        match result {
            Ok(outcome) => {
                let (pages, anchors) = match outcome.good {
                    Some((doc, world, pages, anchors)) => {
                        docs.generation = new_generation;
                        entry.good = Some(Arc::new(Good {
                            version: input.version,
                            generation: new_generation,
                            doc,
                            world,
                            pages: pages.clone(),
                            anchors: anchors.clone(),
                        }));
                        (pages, anchors)
                    }
                    None => match &entry.good {
                        Some(good) => (good.pages.clone(), good.anchors.clone()),
                        None => (Vec::new(), Vec::new()),
                    },
                };
                entry.snapshot = Some(Arc::new(DocSnapshot {
                    version: input.version,
                    ok: outcome.ok,
                    pages,
                    diagnostics: outcome.diagnostics,
                    anchors,
                    compile_ms,
                }));
            }
            Err(payload) => {
                let (pages, anchors) = match &entry.good {
                    Some(good) => (good.pages.clone(), good.anchors.clone()),
                    None => (Vec::new(), Vec::new()),
                };
                entry.snapshot = Some(Arc::new(DocSnapshot {
                    version: input.version,
                    ok: false,
                    pages,
                    diagnostics: vec![Diagnostic {
                        error: true,
                        message: format!("internal compiler error: {}", panic_message(&*payload)),
                        hints: Vec::new(),
                        file: None,
                        line: 0,
                        column: 0,
                    }],
                    anchors,
                    compile_ms,
                }));
            }
        }
        inner.notify();
    }
}

enum Task {
    Action(Action),
    Page(PageKey),
}

pub(crate) fn render_worker(inner: Arc<Inner>) {
    loop {
        let task = {
            let mut docs = inner.docs.lock();
            loop {
                if inner.shutdown.load(Ordering::SeqCst) {
                    return;
                }
                if let Some(action) = docs.actions.pop_front() {
                    break Task::Action(action);
                }
                if let Some(key) = docs.page_queue.pop_back() {
                    break Task::Page(key);
                }
                inner.cv_render.wait(&mut docs);
            }
        };
        match task {
            Task::Page(key) => render_page_task(&inner, key),
            Task::Action(Action::Jump { id, page, x, y }) => {
                let good = inner.docs.lock().map.get(&id).and_then(|e| e.good.clone());
                let found = good.and_then(|good| {
                    catch_unwind(AssertUnwindSafe(|| jump(&good, page, x, y)))
                        .ok()
                        .flatten()
                });
                if let Some(pos) = found {
                    inner.docs.lock().jumps.insert(id, pos);
                    inner.notify();
                }
            }
            Task::Action(Action::Export { id, out, format }) => {
                let good = inner.docs.lock().map.get(&id).and_then(|e| e.good.clone());
                let result = match good {
                    None => Err("nothing to export: the document has not compiled yet".to_string()),
                    Some(good) => catch_unwind(AssertUnwindSafe(|| {
                        export::export(&inner, &good, &out, &format)
                    }))
                    .unwrap_or_else(|p| Err(format!("internal error: {}", panic_message(&*p)))),
                };
                inner.docs.lock().exports.insert(id, result);
                inner.notify();
            }
            Task::Action(Action::Pdf { id }) => {
                let good = inner.docs.lock().map.get(&id).and_then(|e| e.good.clone());
                let Some(good) = good else {
                    inner.docs.lock().pdf_pending.remove(&id);
                    continue;
                };
                let result = catch_unwind(AssertUnwindSafe(|| export::pdf_bytes(&good, None, None)))
                    .unwrap_or_else(|p| Err(format!("internal error: {}", panic_message(&*p))));
                let mut docs = inner.docs.lock();
                docs.pdf_pending.remove(&id);
                let same_doc = docs
                    .map
                    .get(&id)
                    .and_then(|e| e.good.as_ref())
                    .is_some_and(|g| Arc::ptr_eq(g, &good));
                if same_doc {
                    let result = result.map(Arc::new).map_err(Arc::from);
                    docs.pdfs.insert(id, (good.version, result));
                }
                drop(docs);
                inner.notify();
            }
        }
    }
}

fn render_page_task(inner: &Arc<Inner>, key: PageKey) {
    let (id, page, ppp_bits) = key;
    let good = {
        let mut docs = inner.docs.lock();
        let good = docs.map.get(&id).and_then(|e| e.good.clone());
        if good.as_ref().is_none_or(|g| page as usize >= g.pages.len()) {
            docs.page_pending.remove(&key);
            return;
        }
        good
    };
    let Some(good) = good else { return };
    let ppp = f32::from_bits(ppp_bits);
    let rendered = catch_unwind(AssertUnwindSafe(|| {
        let opts = typst_render::RenderOptions {
            pixel_per_pt: typst::utils::Scalar::new(f64::from(ppp)),
            render_bleed: false,
        };
        let pixmap = typst_render::render(&good.doc.pages()[page as usize], &opts);
        PageImage {
            version: good.version,
            page,
            pixels_per_pt: ppp,
            width: pixmap.width(),
            height: pixmap.height(),
            rgba: pixmap.take(),
        }
    }));
    {
        let mut docs = inner.docs.lock();
        docs.page_pending.remove(&key);
        match rendered {
            Ok(image) => {
                let size = image.rgba.len() + 128;
                docs.pages.insert(
                    key,
                    CachedPage {
                        image: Arc::new(image),
                        generation: good.generation,
                    },
                    size,
                );
            }
            Err(_) => {
                docs.page_failed.insert((key, good.generation));
            }
        }
    }
    inner.notify();
}

fn jump(good: &Good, page: u32, x: f32, y: f32) -> Option<(u32, u32)> {
    use typst::World;
    use typst::introspection::PagedPosition;
    use typst::layout::{Abs, Point};
    let position = PagedPosition {
        page: std::num::NonZeroUsize::new(page as usize + 1)?,
        point: Point::new(Abs::pt(f64::from(x)), Abs::pt(f64::from(y))),
    };
    match typst_ide::jump_from_click(&*good.world, &*good.doc, &position)? {
        typst_ide::Jump::File(id, offset) if id == good.world.main() => {
            let (line, column) = good
                .world
                .main_source()
                .lines()
                .byte_to_line_column(offset)?;
            Some((line as u32, column as u32))
        }
        _ => None,
    }
}
