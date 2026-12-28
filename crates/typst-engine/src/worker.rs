use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use crate::doc::Good;
use crate::math::MathJob;
use crate::{
    Action, CachedPage, Diagnostic, DocSnapshot, FONT_WAIT, IdeAnswer, IdeReply, Inner, MATH_BATCH,
    MathEntry, MathImage, PageImage, PageKey, SourceTarget, doc, export, ide, math, panic_message,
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
        let age = if inner.docs.lock().map.is_empty() {
            2
        } else {
            20
        };
        inner.evict_cache(64 / MATH_BATCH.max(1), age);
        inner.notify();
    }
}

fn give_back_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        // SAFETY: glibc's malloc_trim takes no pointer and may be called from any thread.
        unsafe { malloc_trim(0) };
    }
}

pub(crate) fn compile_worker(inner: Arc<Inner>) {
    inner.wait_fonts(FONT_WAIT);
    loop {
        comemo::evict(10);
        let (id, instance, input, files, mut sources, epoch) = {
            let mut docs = inner.docs.lock();
            loop {
                if inner.shutdown.load(Ordering::SeqCst) {
                    return;
                }
                if std::mem::take(&mut docs.all_closed) && docs.map.is_empty() {
                    drop(docs);
                    comemo::evict(0);
                    give_back_memory();
                    inner.cache_clears.fetch_add(1, Ordering::Relaxed);
                    docs = inner.docs.lock();
                    continue;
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
                        std::mem::take(&mut entry.sources),
                        entry.epoch,
                    );
                }
                inner.cv_compile.wait(&mut docs);
            }
        };

        let shared = inner.shared();
        inner.compiles.fetch_add(1, Ordering::Relaxed);
        let started = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| {
            doc::compile(&shared, &input, files, &mut sources, epoch)
        }));
        let compile_ms = started.elapsed().as_secs_f32() * 1000.0;

        let mut docs = inner.docs.lock();
        let docs = &mut *docs;
        let new_generation = docs.generation + 1;
        let Some(entry) = docs.map.get_mut(&id).filter(|e| e.instance == instance) else {
            continue;
        };
        entry.compiling = false;
        entry.sources = sources;
        let outcome = result.unwrap_or_else(|payload| doc::Outcome {
            ok: false,
            diagnostics: vec![Diagnostic::plain(format!(
                "internal compiler error: {}",
                panic_message(&*payload)
            ))],
            anchors: Vec::new(),
            anchors_ms: 0.0,
            files: Default::default(),
            stamps: Default::default(),
            no_main: false,
            good: None,
        });
        let mut snapshot = DocSnapshot {
            version: input.version,
            ok: outcome.ok,
            pages: Vec::new(),
            diagnostics: outcome.diagnostics,
            anchors: outcome.anchors,
            anchors_version: input.version,
            layout: 0,
            anchors_ms: outcome.anchors_ms,
            files: Arc::new(outcome.files),
            stamps: Arc::new(outcome.stamps),
            no_main: outcome.no_main,
            compile_ms,
        };
        match (outcome.good, &entry.snapshot) {
            (Some((doc, world, pages)), _) => {
                docs.generation = new_generation;
                snapshot.layout = new_generation;
                snapshot.pages.clone_from(&pages);
                entry.good = Some(Arc::new(Good {
                    version: input.version,
                    generation: new_generation,
                    doc,
                    world,
                    pages,
                }));
            }
            (None, Some(last)) => {
                snapshot.pages.clone_from(&last.pages);
                snapshot.anchors.clone_from(&last.anchors);
                snapshot.anchors_version = last.anchors_version;
                snapshot.layout = last.layout;
                let files = Arc::make_mut(&mut snapshot.files);
                files.extend(last.files.iter().map(|(p, a)| (p.clone(), a.clone())));
            }
            (None, None) => {}
        }
        entry.snapshot = Some(Arc::new(snapshot));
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
            Task::Action(Action::Jump {
                id,
                click,
                page,
                x,
                y,
            }) => {
                let good = inner.docs.lock().map.get(&id).and_then(|e| e.good.clone());
                let found = good
                    .and_then(|good| {
                        catch_unwind(AssertUnwindSafe(|| jump(&good, page, x, y))).ok()
                    })
                    .unwrap_or(SourceTarget::Nothing);
                inner.docs.lock().jumps.insert(id, (click, found));
                inner.notify();
            }
            Task::Action(Action::Export {
                id,
                out,
                format,
                write,
                stops,
            }) => {
                let good = inner.docs.lock().map.get(&id).and_then(|e| e.good.clone());
                let mut job = export::Job::new(&inner, write, stops);
                let result = match good {
                    None => Err("nothing to export: the document has not compiled yet".to_string()),
                    Some(good) => catch_unwind(AssertUnwindSafe(|| {
                        export::export(&mut job, &good, &out, &format)
                    }))
                    .unwrap_or_else(|p| Err(format!("internal error: {}", panic_message(&*p)))),
                };
                let result = result.map_err(|e| job.error(e));
                inner.docs.lock().exports.insert(id, result);
                inner.notify();
            }
            Task::Action(Action::Pdf { id }) => {
                let good = inner.docs.lock().map.get(&id).and_then(|e| e.good.clone());
                let Some(good) = good else {
                    inner.docs.lock().pdf_pending.remove(&id);
                    continue;
                };
                let result =
                    catch_unwind(AssertUnwindSafe(|| export::pdf_bytes(&good, None, None)))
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
                    docs.pdfs.insert(id, (good.generation, result));
                }
                drop(docs);
                inner.notify();
            }
        }
    }
}

pub(crate) fn ide_worker(inner: Arc<Inner>) {
    loop {
        let (id, seq, req) = {
            let mut docs = inner.docs.lock();
            loop {
                if inner.shutdown.load(Ordering::SeqCst) {
                    return;
                }
                if let Some(job) = docs.ide_queue.pop_front() {
                    break job;
                }
                inner.cv_ide.wait(&mut docs);
            }
        };
        let (mut cache, good) = {
            let mut docs = inner.docs.lock();
            if docs.ide_latest.get(&id) != Some(&seq) {
                continue;
            }
            let good = req.doc.and_then(|d| docs.map.get(&d)?.good.clone());
            (docs.ide_cache.remove(&id).unwrap_or_default(), good)
        };
        let shared = inner.shared();
        let started = Instant::now();
        let answer = catch_unwind(AssertUnwindSafe(|| {
            ide::answer(&shared, &mut cache, good.as_ref().map(|g| &*g.doc), &req)
        }))
        .unwrap_or(IdeAnswer::Nothing);
        let reply = IdeReply {
            ask: req.ask,
            version: req.version,
            cursor: req.cursor,
            answer,
            ms: started.elapsed().as_secs_f32() * 1000.0,
        };
        let mut docs = inner.docs.lock();
        if docs.ide_latest.contains_key(&id) {
            docs.ide_cache.insert(id, cache);
        }
        if docs.ide_latest.get(&id) == Some(&seq) {
            docs.ide.insert(id, reply);
            drop(docs);
            inner.notify();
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
            layout: good.generation,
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

fn jump(good: &Good, page: u32, x: f32, y: f32) -> SourceTarget {
    use typst::introspection::PagedPosition;
    use typst::layout::{Abs, Point};
    let Some(number) = std::num::NonZeroUsize::new(page as usize + 1) else {
        return SourceTarget::Nothing;
    };
    let at = |point: Point| {
        typst_ide::jump_from_click(
            &*good.world,
            &*good.doc,
            &PagedPosition {
                page: number,
                point,
            },
        )
    };
    let click = Point::new(Abs::pt(f64::from(x)), Abs::pt(f64::from(y)));
    let found = at(click).or_else(|| {
        let frame = &good.doc.pages().get(page as usize)?.frame;
        nearest_glyph(frame, click).and_then(at)
    });
    match found {
        Some(typst_ide::Jump::File(id, offset)) => good.world.target(id, offset),
        _ => SourceTarget::Nothing,
    }
}

const NEAR_PT: f64 = 24.0;

fn nearest_glyph(
    frame: &typst::layout::Frame,
    click: typst::layout::Point,
) -> Option<typst::layout::Point> {
    use typst::layout::{Abs, FrameItem, Point, Transform};
    fn walk(
        frame: &typst::layout::Frame,
        ts: Transform,
        click: Point,
        best: &mut Option<(f64, Point)>,
    ) {
        for (pos, item) in frame.items() {
            let here = ts.pre_concat(Transform::translate(pos.x, pos.y));
            match item {
                FrameItem::Group(group) => {
                    walk(&group.frame, here.pre_concat(group.transform), click, best);
                }
                FrameItem::Text(text) => {
                    let mut x = Abs::zero();
                    for glyph in &text.glyphs {
                        let w = glyph.x_advance.at(text.size);
                        let p = Point::new(x + w / 2.0, -text.size / 2.0).transform(here);
                        x += w;
                        if glyph.span.0.is_detached() {
                            continue;
                        }
                        let d = ((p.x - click.x).to_pt() / 4.0).hypot((p.y - click.y).to_pt());
                        if best.is_none_or(|b| d < b.0) {
                            *best = Some((d, p));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut best = None;
    walk(frame, Transform::identity(), click, &mut best);
    best.filter(|b| b.0 <= NEAR_PT).map(|b| b.1)
}
