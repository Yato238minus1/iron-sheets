use crate::preview::markdown::images::{ImageCache, ImgInfo};
use crate::state::AppState;
#[cfg(feature = "quotes")]
use egui::{Align, Layout, UiBuilder, vec2};
use egui::{Color32, Rect, pos2};
use iron_sheets_app_core::i18n::{fill, tr};
#[cfg(feature = "quotes")]
use iron_sheets_app_core::newtab::{Quote, line, load_settled};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

type Stamp = Vec<Option<(SystemTime, u64)>>;
type Loaded<T> = Option<(Stamp, T, Option<String>, bool)>;
type Images = Arc<[(String, PathBuf)]>;

#[cfg(feature = "quotes")]
type Quotes = (Arc<[Quote]>, Arc<[String]>);

const RECHECK: Duration = Duration::from_secs(2);
#[cfg(feature = "quotes")]
const SETTLE: Duration = Duration::from_millis(300);
const KEEP_SHOWN: usize = 4;

struct Live<T> {
    key: String,
    stamp: Option<Stamp>,
    value: T,
    good: bool,
    dirty: bool,
    checked: Option<Instant>,
    rx: Option<Receiver<Loaded<T>>>,
    last_err: Option<String>,
}

impl<T: Default> Default for Live<T> {
    fn default() -> Self {
        Live {
            key: String::new(),
            stamp: None,
            value: T::default(),
            good: false,
            dirty: false,
            checked: None,
            rx: None,
            last_err: None,
        }
    }
}

fn stamp(paths: &[PathBuf]) -> Stamp {
    paths
        .iter()
        .map(|p| {
            let m = std::fs::metadata(p).ok()?;
            Some((m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()))
        })
        .collect()
}

impl<T: Default + Send + 'static> Live<T> {
    fn poll(
        &mut self,
        ctx: &egui::Context,
        key: String,
        paths: Vec<PathBuf>,
        load: impl FnOnce(&[PathBuf]) -> (T, Option<String>, bool) + Send + 'static,
    ) -> Option<String> {
        if key != self.key {
            *self = Live {
                key,
                ..Live::default()
            };
        }
        let due = self.dirty
            || self.stamp.is_none()
            || self.checked.is_none_or(|t| t.elapsed() >= RECHECK);
        if self.rx.is_none() && due {
            (self.dirty, self.checked) = (false, Some(Instant::now()));
            let (tx, rx) = std::sync::mpsc::channel();
            let (old, ctx) = (self.stamp.clone(), ctx.clone());
            let spawned = std::thread::Builder::new()
                .name("iron-sheets-newtab".into())
                .spawn(move || {
                    let s = stamp(&paths);
                    if Some(&s) == old.as_ref() {
                        let _ = tx.send(None);
                    } else {
                        let (v, e, usable) = load(&paths);
                        let _ = tx.send(Some((s, v, e, usable)));
                        crate::platform_egui::wake_root(&ctx);
                    }
                });
            if spawned.is_ok() {
                self.rx = Some(rx);
            }
        }
        let r = self.rx.as_ref().map(Receiver::try_recv)?;
        if !matches!(r, Err(TryRecvError::Empty)) {
            self.rx = None;
        }
        match r {
            Err(TryRecvError::Empty) | Ok(None) => None,
            Err(TryRecvError::Disconnected) => Some(tr("Reading a new-tab file failed").into()),
            Ok(Some((s, v, e, usable))) => {
                self.stamp = Some(s);
                if usable || !self.good {
                    self.value = v;
                }
                self.good |= usable;
                if e == self.last_err {
                    return None;
                }
                self.last_err.clone_from(&e);
                e
            }
        }
    }
}

#[derive(Default)]
pub struct NewTabUi {
    #[cfg(feature = "quotes")]
    quotes: Live<Quotes>,
    images: ImageCache,
    list: Live<Images>,
    image_list: Images,
    image_keys: Arc<[String]>,
    image_failed: Vec<PathBuf>,
    picked: rustc_hash::FxHashMap<u64, PathBuf>,
    prefetched: Option<(u64, u64, u64)>,
    page_drawn: bool,
    px: egui::Vec2,
    pub shown: Option<PathBuf>,
}

impl NewTabUi {
    pub fn fs_changed(&mut self, path: Option<&Path>) {
        #[cfg(feature = "quotes")]
        {
            self.quotes.dirty = true;
        }
        self.list.dirty = true;
        match path {
            Some(p) => self.images.forget(p),
            None => self.images.forget_files(),
        };
    }

    pub fn textures(&self) -> usize {
        self.images.loaded()
    }

    pub fn in_flight_decodes(&self) -> usize {
        self.images.in_flight()
    }

    pub fn loading_lists(&self) -> bool {
        #[cfg(feature = "quotes")]
        if self.quotes.rx.is_some() {
            return true;
        }
        self.list.rx.is_some()
    }
}

const IMAGE_DOMAIN: u64 = 0x1a6e;
#[cfg(feature = "quotes")]
const QUOTE_DOMAIN: u64 = 0x9007e;

fn abs(state: &AppState, p: &str) -> PathBuf {
    if p.trim().is_empty() {
        PathBuf::new()
    } else {
        let p = iron_sheets_app_core::settings_model::expand_home(p.trim());
        state.dirs.config.join(p)
    }
}

fn decodable(p: &Path) -> bool {
    #[cfg(feature = "svg")]
    if iron_sheets_core::FileKind::from_path(p) == iron_sheets_core::FileKind::Svg {
        return true;
    }
    image::ImageFormat::from_path(p).is_ok_and(|f| f.reading_enabled())
}

pub fn folder_images(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .filter(|d| !d.file_name().as_encoded_bytes().starts_with(b"."))
        .map(|d| d.path())
        .filter(|p| decodable(p) && !p.is_dir())
        .collect();
    v.sort();
    Ok(v)
}

fn expand(entries: &[String], paths: &[PathBuf]) -> (Images, Option<String>, bool) {
    let (mut out, mut errs) = (Vec::new(), Vec::new());
    for (e, p) in entries.iter().zip(paths) {
        if !p.is_dir() {
            out.push((e.clone(), p.clone()));
            continue;
        }
        match folder_images(p) {
            Ok(v) => out.extend(v.into_iter().map(|f| (f.to_string_lossy().into_owned(), f))),
            Err(x) => errs.push(fill(
                tr("New-tab image folder {folder}: {error}"),
                &[("folder", e), ("error", &x.to_string())],
            )),
        }
    }
    let err = (!errs.is_empty()).then(|| errs.join("\n"));
    (out.into(), err, true)
}

fn refresh_list(ctx: &egui::Context, state: &mut AppState) {
    let entries = state
        .ui
        .eff
        .get(
            &state.config,
            state.settings.theme.as_ref(),
            &state.settings.snippets,
            (state.config_gen, state.settings_gen),
        )
        .newtab_images
        .clone();
    let paths = entries.iter().map(|e| abs(state, e)).collect();
    let n = &mut state.ui.newtab;
    let key = entries.join("\n");
    if let Some(e) = n.list.poll(ctx, key, paths, move |p| expand(&entries, p)) {
        state.status.error(e);
    }
    let n = &mut state.ui.newtab;
    if !Arc::ptr_eq(&n.image_list, &n.list.value) {
        n.image_list = n.list.value.clone();
        n.image_keys = n.image_list.iter().map(|(k, _)| k.clone()).collect();
        n.prefetched = None;
        let now: rustc_hash::FxHashSet<&Path> =
            n.image_list.iter().map(|(_, p)| p.as_path()).collect();
        n.picked.retain(|_, p| now.contains(p.as_path()));
        for p in n.image_failed.drain(..) {
            n.images.forget(&p);
        }
    }
}

pub fn image_lines(ctx: &egui::Context, state: &mut AppState) -> Arc<[String]> {
    refresh_list(ctx, state);
    state.ui.newtab.image_keys.clone()
}

fn pick(fixed: &str, list: &[(String, PathBuf)], seed: u64) -> Option<PathBuf> {
    iron_sheets_app_core::tabs::choose(
        list,
        |(k, _)| !fixed.is_empty() && k == fixed,
        seed,
        IMAGE_DOMAIN,
    )
    .map(|i| list[i].1.clone())
}

fn tab_image(state: &mut AppState, tab_id: u64) -> Option<PathBuf> {
    let seed = state.tabs.tabs.iter().find(|t| t.id == tab_id)?.seed;
    let fixed = &state.config.newtab_image_pick;
    let n = &mut state.ui.newtab;
    if !fixed.is_empty() && n.image_list.iter().any(|(k, _)| k == fixed) {
        return pick(fixed, &n.image_list, seed);
    }
    if let Some(p) = n.picked.get(&tab_id) {
        return Some(p.clone());
    }
    let p = pick("", &n.image_list, seed)?;
    n.picked.insert(tab_id, p.clone());
    Some(p)
}

fn fetch(images: &mut ImageCache, path: &Path, px: egui::Vec2) -> Option<egui::TextureHandle> {
    let ImgInfo::Known([w, h]) = images.info(path) else {
        return None;
    };
    let k = (px.x / w as f32).max(px.y / h.max(1) as f32);
    images.hint(path, w as f32 * k);
    images.texture(path)
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, tab_id: u64) {
    refresh_list(ui.ctx(), state);
    let full = ui.max_rect();
    let image = tab_image(state, tab_id);
    let n = &mut state.ui.newtab;
    n.px = full.size() * ui.ctx().pixels_per_point();
    n.page_drawn = true;
    let Some(path) = image else {
        return;
    };
    n.images.poll(ui.ctx());
    if let ImgInfo::Failed(e) = n.images.info(&path) {
        if !n.image_failed.contains(&path) {
            state.status.error(fill(
                tr("New-tab background image {file}: {error}"),
                &[("file", &path.display().to_string()), ("error", &e)],
            ));
            n.image_failed.push(path);
        }
    } else if let Some(tex) = fetch(&mut n.images, &path, n.px) {
        let [w, h] = tex.resolution();
        let k = (full.width() / w as f32).max(full.height() / h as f32);
        let (fu, fv) = (
            full.width() / (w as f32 * k),
            full.height() / (h as f32 * k),
        );
        let uv = Rect::from_min_max(
            pos2((1.0 - fu) / 2.0, (1.0 - fv) / 2.0),
            pos2((1.0 + fu) / 2.0, (1.0 + fv) / 2.0),
        );
        ui.painter_at(full)
            .image(tex.id(), full, uv, Color32::from_white_alpha(60));
        n.shown = Some(path);
    } else {
        return;
    }
    let seed = state.tabs.next_seed();
    let n = &mut state.ui.newtab;
    if let Some(next) = pick(&state.config.newtab_image_pick, &n.image_list, seed) {
        fetch(&mut n.images, &next, n.px);
    }
}

pub fn prefetch(ctx: &egui::Context, state: &mut AppState) {
    let n = &mut state.ui.newtab;
    if std::mem::take(&mut n.page_drawn) {
        n.images.keep_recent(KEEP_SHOWN);
    } else {
        n.images.keep_recent(1);
    }
    if n.images.in_flight() > 0 {
        n.images.poll(ctx);
    }
    let at = (state.tabs.next_seed(), state.config_gen, state.settings_gen);
    if state.ui.newtab.prefetched == Some(at) {
        return;
    }
    refresh_list(ctx, state);
    let next = pick(
        &state.config.newtab_image_pick,
        &state.ui.newtab.image_list,
        at.0,
    );
    let n = &mut state.ui.newtab;
    if n.px == egui::Vec2::ZERO {
        n.px = ctx.content_rect().size() * ctx.pixels_per_point();
    }
    let Some(path) = next else {
        if n.list.stamp.is_some() {
            n.prefetched = Some(at);
        }
        return;
    };
    if !matches!(n.images.info(&path), ImgInfo::Unknown) {
        n.prefetched = Some(at);
        let px = n.px;
        fetch(&mut n.images, &path, px);
        n.images.poll(ctx);
    }
}

#[cfg(feature = "quotes")]
fn quotes_setting(state: &mut AppState) -> (bool, String) {
    let e = state.ui.eff.get(
        &state.config,
        state.settings.theme.as_ref(),
        &state.settings.snippets,
        (state.config_gen, state.settings_gen),
    );
    (e.newtab_quotes, e.newtab_quotes_file.clone())
}

#[cfg(feature = "quotes")]
pub fn quote(ui: &mut egui::Ui, state: &mut AppState, tab_id: u64, full: Rect) {
    let (on, file) = quotes_setting(state);
    if !on {
        return;
    }
    let seed = state
        .tabs
        .tabs
        .iter()
        .find(|t| t.id == tab_id)
        .map(|t| t.seed);
    load_quotes(ui.ctx(), state, &file);
    let list = &state.ui.newtab.quotes.value.0;
    let Some(q) = seed
        .and_then(|s| {
            let fixed = &state.config.newtab_quote;
            iron_sheets_app_core::tabs::choose(
                list,
                |q| !fixed.is_empty() && line(q) == *fixed,
                s,
                QUOTE_DOMAIN,
            )
        })
        .and_then(|i| list.get(i))
    else {
        return;
    };
    draw_quote(ui, q, full);
}

#[cfg(feature = "quotes")]
fn load_quotes(ctx: &egui::Context, state: &mut AppState, file: &str) {
    let path = abs(state, file);
    let file = path.display().to_string();
    let lang = iron_sheets_app_core::i18n::current();
    let key = format!("{file}\n{lang:?}");
    let err = state.ui.newtab.quotes.poll(ctx, key, vec![path], move |_| {
        let (list, err) = load_settled(&file, SETTLE);
        let lines = list.iter().map(line).collect();
        let usable = err.is_none();
        ((list.into(), lines), err, usable)
    });
    if let Some(e) = err {
        state.status.error(e);
    }
}

#[cfg(feature = "quotes")]
pub fn quote_lines(ctx: &egui::Context, state: &mut AppState) -> Arc<[String]> {
    let file = quotes_setting(state).1;
    load_quotes(ctx, state, &file);
    state.ui.newtab.quotes.value.1.clone()
}

#[cfg(feature = "quotes")]
fn draw_quote(ui: &mut egui::Ui, q: &Quote, full: Rect) {
    let w = (full.width() - 40.0).clamp(0.0, 640.0);
    let mut text = egui::RichText::new(q.text.trim());
    if crate::theme::has_italic_face(false) {
        let size = egui::TextStyle::Body.resolve(ui.style()).size;
        text = text.font(egui::FontId::new(
            size,
            crate::theme::families().preview_italic,
        ));
    }
    let author = q
        .author
        .as_deref()
        .map(|a| a.trim_start_matches(['—', '–', '-', ' ']).trim())
        .filter(|a| !a.is_empty())
        .map(|a| egui::RichText::new(format!("— {a}")).weak());
    let spacing = ui.spacing().item_spacing.y;
    let height = |t: &egui::RichText| {
        egui::WidgetText::from(t.clone())
            .into_galley(ui, Some(egui::TextWrapMode::Wrap), w, egui::TextStyle::Body)
            .size()
            .y
    };
    let h = height(&text) + author.as_ref().map_or(0.0, |a| spacing + height(a));
    let gap = 14.0;
    let top = (full.bottom() - gap - h - spacing).max(ui.cursor().top() + gap);
    let rect = Rect::from_min_size(pos2(full.center().x - w / 2.0, top), vec2(w, h));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            ui.add(egui::Label::new(text).wrap());
            if let Some(a) = author {
                ui.add(egui::Label::new(a).wrap());
            }
        },
    );
    ui.add_space(gap);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("iron-sheets-newtab-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("dir");
        d
    }

    #[cfg(unix)]
    #[test]
    fn folders_list_images_but_not_hidden_files_and_keep_odd_names() {
        use std::os::unix::ffi::OsStrExt;
        let d = tmp("list");
        let odd = d.join(std::ffi::OsStr::from_bytes(b"\xffodd.png"));
        for p in [
            d.join("a.png"),
            d.join(".hidden.png"),
            d.join("._a.png"),
            d.join("notes.txt"),
            odd.clone(),
        ] {
            std::fs::write(p, b"x").expect("write");
        }
        std::fs::create_dir(d.join("dir.png")).expect("dir");
        let other = tmp("other");
        std::os::unix::fs::symlink(&other, d.join("link.png")).expect("link");
        std::os::unix::fs::symlink(d.join("a.png"), d.join("b.png")).expect("link");
        let got = folder_images(&d).expect("list");
        assert_eq!(got, [d.join("a.png"), d.join("b.png"), odd]);
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_folder_keeps_the_others_updating_and_is_reported_once() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("fail");
        let (good, bad) = (d.join("good"), d.join("bad"));
        std::fs::create_dir(&good).expect("dir");
        std::fs::create_dir(&bad).expect("dir");
        std::fs::write(good.join("a.png"), b"x").expect("write");
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o000)).expect("chmod");
        if std::fs::read_dir(&bad).is_ok() {
            return;
        }
        let entries: Vec<String> = [&good, &bad].map(|p| p.display().to_string()).into();
        let paths = vec![good.clone(), bad.clone()];
        let ctx = egui::Context::default();
        let mut live: Live<Images> = Live::default();
        let run = |live: &mut Live<Images>, want: usize| {
            let mut errors = 0;
            for _ in 0..400 {
                let e = entries.clone();
                errors += usize::from(
                    live.poll(&ctx, "k".into(), paths.clone(), move |p| expand(&e, p))
                        .is_some(),
                );
                if live.value.len() == want && live.rx.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            errors
        };
        assert_eq!(run(&mut live, 1), 1);
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(good.join("b.png"), b"x").expect("write");
        std::fs::write(good.join("c.png"), b"x").expect("write");
        live.dirty = true;
        let again = run(&mut live, 3);
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(
            live.value.len(),
            3,
            "the healthy folder's new images arrive"
        );
        assert_eq!(again, 0, "the same failure is not reported again");
    }
}
