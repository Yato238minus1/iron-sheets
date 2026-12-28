use super::mermaid::{DiagramText, Edge, Flow, Job, Label, Link, Motion, Rendered};
use egui::{ColorImage, Rect, pos2};
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const VERSION: &str = "iron-sheets-mermaid-8 merman-0.13.1";
const MAX_FILES: usize = 400;
const MAX_BYTES: u64 = 200 << 20;

static DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

fn file(dir: &Path, job: &Job) -> PathBuf {
    let key = rustc_hash::FxBuildHasher.hash_one((
        VERSION,
        job.syntax,
        &job.source,
        &job.board,
        job.dark,
        job.w_pts.to_bits(),
        job.ppp.to_bits(),
    ));
    dir.join(format!("{key:016x}.bin"))
}

pub fn load(job: &Job) -> Option<Rendered> {
    load_from(DIR.get()?, job)
}

pub fn store(job: &Job, r: &Rendered) {
    let Some(dir) = DIR.get() else { return };
    if job.px_w.is_some() {
        return;
    }
    let (dir, job, r) = (
        dir.clone(),
        job.clone(),
        Rendered {
            dims: r.dims,
            image: r.image.clone(),
            text: r.text.clone(),
        },
    );
    let _ = std::thread::Builder::new()
        .name("iron-sheets-mermaid-cache".into())
        .spawn(move || {
            store_to(&dir, &job, &r);
            prune(&dir);
        });
}

fn load_from(dir: &Path, job: &Job) -> Option<Rendered> {
    if job.px_w.is_some() {
        return None;
    }
    let bytes = std::fs::read(file(dir, job)).ok()?;
    let mut r = Reader(&bytes);
    let dims = [r.u32()?, r.u32()?];
    let size = [r.f32()?, r.f32()?];
    let n = r.u32()? as usize;
    let mut labels = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        let rect = r.rect()?;
        let size = r.f32()?;
        let text = r.str()?;
        let shape = if r.u8()? == 1 { Some(r.rect()?) } else { None };
        let link = match r.u8()? {
            1 => Some(Link::Url(r.str()?)),
            2 => Some(Link::Note(r.str()?)),
            _ => None,
        };
        let node = if r.u8()? == 1 { Some(r.str()?) } else { None };
        let edge = Some(r.u32()? as usize).filter(|&e| e != u32::MAX as usize);
        labels.push(Label {
            rect,
            text,
            size,
            link,
            shape,
            node,
            edge,
        });
    }
    let n = r.u32()? as usize;
    let mut edges = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        let (from, to) = (r.str()?, r.str()?);
        let k = r.u32()? as usize;
        let mut points = Vec::with_capacity(k.min(1024));
        for _ in 0..k {
            points.push(pos2(r.f32()?, r.f32()?));
        }
        edges.push(Edge { from, to, points });
    }
    let n = r.u32()? as usize;
    let mut flows = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        let k = r.u32()? as usize;
        let mut points = Vec::with_capacity(k.min(4096));
        for _ in 0..k {
            points.push(pos2(r.f32()?, r.f32()?));
        }
        let [cr, cg, cb, ca] = r.take::<4>()?;
        flows.push(Flow {
            points,
            color: egui::Color32::from_rgba_premultiplied(cr, cg, cb, ca),
            width: r.f32()?,
            dash: [r.f32()?, r.f32()?],
            speed: r.f32()?,
        });
    }
    let n = r.u32()? as usize;
    let mut motions = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        let mut pts = || -> Option<Vec<egui::Pos2>> {
            let k = r.u32()? as usize;
            let mut v = Vec::with_capacity(k.min(4096));
            for _ in 0..k {
                v.push(pos2(r.f32()?, r.f32()?));
            }
            Some(v)
        };
        let (route, shape) = (pts()?, pts()?);
        let [cr, cg, cb, ca] = r.take::<4>()?;
        motions.push(Motion {
            route,
            shape,
            color: egui::Color32::from_rgba_premultiplied(cr, cg, cb, ca),
            travel: r.f32()?,
            period: r.f32()?,
        });
    }
    let n = r.u32()? as usize;
    let mut boards = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        boards.push(r.str()?);
    }
    let n = r.u32()? as usize;
    let mut notes = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        notes.push(r.str()?);
    }
    let png = image::load_from_memory_with_format(r.0, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let image = ColorImage::from_rgba_premultiplied(
        [png.width() as usize, png.height() as usize],
        png.as_raw(),
    );
    Some(Rendered {
        dims,
        image,
        text: Arc::new(DiagramText {
            size,
            labels,
            edges,
            flows,
            motions,
            boards,
            notes,
        }),
    })
}

fn store_to(dir: &Path, job: &Job, r: &Rendered) -> Option<()> {
    let mut b = Vec::new();
    let put_f32 = |b: &mut Vec<u8>, v: f32| b.extend_from_slice(&v.to_le_bytes());
    let put_str = |b: &mut Vec<u8>, s: &str| {
        b.extend_from_slice(&(s.len() as u32).to_le_bytes());
        b.extend_from_slice(s.as_bytes());
    };
    let put_rect = |b: &mut Vec<u8>, r: Rect| {
        [r.min.x, r.min.y, r.max.x, r.max.y]
            .into_iter()
            .for_each(|v| put_f32(b, v));
    };
    b.extend_from_slice(&r.dims[0].to_le_bytes());
    b.extend_from_slice(&r.dims[1].to_le_bytes());
    put_f32(&mut b, r.text.size[0]);
    put_f32(&mut b, r.text.size[1]);
    b.extend_from_slice(&(r.text.labels.len() as u32).to_le_bytes());
    for l in &r.text.labels {
        put_rect(&mut b, l.rect);
        put_f32(&mut b, l.size);
        put_str(&mut b, &l.text);
        match l.shape {
            Some(s) => {
                b.push(1);
                put_rect(&mut b, s);
            }
            None => b.push(0),
        }
        match &l.link {
            Some(Link::Url(u)) => {
                b.push(1);
                put_str(&mut b, u);
            }
            Some(Link::Note(n)) => {
                b.push(2);
                put_str(&mut b, n);
            }
            None => b.push(0),
        }
        match &l.node {
            Some(n) => {
                b.push(1);
                put_str(&mut b, n);
            }
            None => b.push(0),
        }
        let edge = l
            .edge
            .map_or(u32::MAX, |e| e.min(u32::MAX as usize - 1) as u32);
        b.extend_from_slice(&edge.to_le_bytes());
    }
    b.extend_from_slice(&(r.text.edges.len() as u32).to_le_bytes());
    for e in &r.text.edges {
        put_str(&mut b, &e.from);
        put_str(&mut b, &e.to);
        b.extend_from_slice(&(e.points.len() as u32).to_le_bytes());
        for p in &e.points {
            put_f32(&mut b, p.x);
            put_f32(&mut b, p.y);
        }
    }
    b.extend_from_slice(&(r.text.flows.len() as u32).to_le_bytes());
    for f in &r.text.flows {
        b.extend_from_slice(&(f.points.len() as u32).to_le_bytes());
        for p in &f.points {
            put_f32(&mut b, p.x);
            put_f32(&mut b, p.y);
        }
        b.extend_from_slice(&f.color.to_array());
        for v in [f.width, f.dash[0], f.dash[1], f.speed] {
            put_f32(&mut b, v);
        }
    }
    b.extend_from_slice(&(r.text.motions.len() as u32).to_le_bytes());
    for m in &r.text.motions {
        for pts in [&m.route, &m.shape] {
            b.extend_from_slice(&(pts.len() as u32).to_le_bytes());
            for p in pts {
                put_f32(&mut b, p.x);
                put_f32(&mut b, p.y);
            }
        }
        b.extend_from_slice(&m.color.to_array());
        put_f32(&mut b, m.travel);
        put_f32(&mut b, m.period);
    }
    for list in [&r.text.boards, &r.text.notes] {
        b.extend_from_slice(&(list.len() as u32).to_le_bytes());
        for s in list {
            put_str(&mut b, s);
        }
    }
    let [w, h] = r.image.resolution();
    let rgba: Vec<u8> = r
        .image
        .pixels()
        .iter()
        .flat_map(egui::Color32::to_array)
        .collect();
    let enc = image::codecs::png::PngEncoder::new_with_quality(
        &mut b,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    );
    image::ImageEncoder::write_image(
        enc,
        &rgba,
        w as u32,
        h as u32,
        image::ExtendedColorType::Rgba8,
    )
    .ok()?;
    std::fs::create_dir_all(dir).ok()?;
    let path = file(dir, job);
    let tmp = path.with_extension(format!("tmp{:x}", std::process::id()));
    std::fs::write(&tmp, &b).ok()?;
    std::fs::rename(&tmp, &path)
        .ok()
        .or_else(|| std::fs::remove_file(&tmp).ok())
}

fn prune(dir: &Path) {
    prune_to(dir, MAX_FILES, MAX_BYTES);
}

fn prune_to(dir: &Path, max_files: usize, max_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((std::cmp::Reverse(m.modified().ok()?), m.len(), e.path()))
        })
        .collect();
    files.sort();
    let mut total = 0;
    for (k, (_, len, p)) in files.iter().enumerate() {
        total += len;
        if k >= max_files || total > max_bytes {
            let _ = std::fs::remove_file(p);
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (a, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*a)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take::<1>()?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take()?))
    }
    fn rect(&mut self) -> Option<Rect> {
        Some(Rect::from_min_max(
            pos2(self.f32()?, self.f32()?),
            pos2(self.f32()?, self.f32()?),
        ))
    }
    fn str(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        if n > self.0.len() {
            return None;
        }
        let (s, rest) = self.0.split_at(n);
        self.0 = rest;
        String::from_utf8(s.to_vec()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_keeps_the_newest_files_within_its_byte_budget() {
        let dir =
            std::env::temp_dir().join(format!("iron-sheets-mermaid-prune-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let now = std::time::SystemTime::now();
        for (i, len) in [(0u64, 50u64), (1, 30), (2, 30), (3, 10)] {
            let p = dir.join(format!("f{i}"));
            let f = std::fs::File::create(&p).expect("file");
            let _ = f.set_len(len);
            let _ = f.set_modified(now - std::time::Duration::from_secs(100 - i));
        }
        prune_to(&dir, 10, 60);
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .map(|r| {
                r.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        left.sort();
        assert_eq!(left, ["f2", "f3"]);
        prune_to(&dir, 1, 1000);
        assert_eq!(std::fs::read_dir(&dir).map(Iterator::count).ok(), Some(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cached_diagram_comes_back_identical() {
        let dir = std::env::temp_dir().join(format!(
            "iron-sheets-mermaid-cache-test-{}",
            std::process::id()
        ));
        let job = Job {
            syntax: super::super::mermaid::Syntax::Mermaid,
            source: "flowchart LR\n A[fa:fa-car x] -->B\n click A \"https://a.b\"".into(),
            dark: true,
            w_pts: 640.0,
            ppp: 2.0,
            px_w: None,
            board: String::new(),
        };
        assert!(load_from(&dir, &job).is_none());
        let r = super::super::mermaid_render::render(&job).expect("renders");
        store_to(&dir, &job, &r).expect("stored");
        let c = load_from(&dir, &job).expect("cached");
        assert_eq!(
            (c.dims, c.image.resolution(), &c.image.pixels()),
            (r.dims, r.image.resolution(), &r.image.pixels())
        );
        assert_eq!(c.text.size, r.text.size);
        let key = |t: &DiagramText| {
            t.labels
                .iter()
                .map(|l| {
                    (
                        l.rect,
                        l.text.clone(),
                        l.size,
                        l.link.clone(),
                        l.shape,
                        l.node.clone(),
                        l.edge,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(key(&c.text), key(&r.text));
        assert_eq!((&c.text.notes, 1), (&r.text.notes, r.text.notes.len()));
        assert!(!r.text.edges.is_empty() && c.text.edges == r.text.edges);
        assert!(
            c.text.labels.iter().any(|l| l.link.is_some())
                && c.text.labels.iter().any(|l| l.node.is_some()),
            "the test covers a link and a node id"
        );
        assert!(
            load_from(
                &dir,
                &Job {
                    dark: false,
                    ..job.clone()
                }
            )
            .is_none()
        );
        assert!(
            load_from(
                &dir,
                &Job {
                    px_w: Some(4000.0),
                    ..job.clone()
                }
            )
            .is_none()
        );
        #[cfg(feature = "d2")]
        {
            let d2 = Job {
                syntax: super::super::mermaid::Syntax::D2,
                source: "a -> b: {style.animated: true}\nb -> c: {icon.style.animated: 2/s}\nlayers: { x: { c } }\n".into(),
                ..job.clone()
            };
            let r = super::super::mermaid_render::render(&d2).expect("renders");
            store_to(&dir, &d2, &r).expect("stored");
            let c = load_from(&dir, &d2).expect("cached");
            assert!(!r.text.flows.is_empty() && c.text.flows == r.text.flows);
            assert!(!r.text.motions.is_empty() && c.text.motions == r.text.motions);
            assert_eq!(c.text.boards, ["layers.x"]);
            let other = Job {
                board: "layers.x".into(),
                ..d2
            };
            assert!(
                load_from(&dir, &other).is_none(),
                "the board is part of the key"
            );
        }
        let f = file(&dir, &job);
        let bytes = std::fs::read(&f).expect("file");
        std::fs::write(&f, &bytes[..bytes.len() / 2]).expect("truncate");
        assert!(load_from(&dir, &job).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
