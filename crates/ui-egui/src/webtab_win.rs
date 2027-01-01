use crate::command::Command;
use crate::icons::Icon;
use crate::state::AppState;
use egui::{Id, RichText};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::webview::WebOp;
use iron_sheets_app_core::webview::protocol::is_web_url;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebView, WebViewBuilder};

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Back,
    Forward,
    Reload,
    Retry,
}

#[derive(Default)]
struct Shared {
    url: Option<String>,
    title: Option<String>,
    loading: Option<bool>,
    popup: Option<String>,
    wheel: f32,
}

#[derive(Clone, PartialEq)]
struct EmbedKey {
    rg: u64,
    tab: u64,
    note: PathBuf,
    url: String,
    nth: usize,
}

struct EmbedWant {
    key: EmbedKey,
    rect: egui::Rect,
    clip: egui::Rect,
    layer: egui::LayerId,
}

struct EmbedView {
    key: EmbedKey,
    wv: Result<WebView, String>,
    shared: Arc<Mutex<Shared>>,
    placed: Option<Placed>,
    zoom: f32,
    visible: bool,
    seen: u64,
    text: u64,
}

type Placed = ([i32; 4], [i32; 4]);

pub struct Inline {
    rg: u64,
    tab: u64,
    trusted: bool,
    shown: Arc<rustc_hash::FxHashSet<(PathBuf, String)>>,
}

const MAX_EMBEDS: usize = 8;

const FRAME_URL: &str = "embed://localhost/";

const WHEEL: &str = r"(() => {
  const scrolls = (e, dy) => {
    const page = e === document.scrollingElement;
    if (!page && !/auto|scroll/.test(getComputedStyle(e).overflowY)) return false;
    if (page && getComputedStyle(e).overflowY === 'hidden') return false;
    return dy < 0 ? e.scrollTop > 0 : e.scrollTop + e.clientHeight < e.scrollHeight - 1;
  };
  addEventListener('wheel', ev => {
    if (ev.defaultPrevented || ev.ctrlKey || !ev.deltaY) return;
    for (const e of ev.composedPath()) {
      if (e instanceof Element && scrolls(e, ev.deltaY)) return;
    }
    const unit = ev.deltaMode === 1 ? 40 : ev.deltaMode === 2 ? innerHeight : 1;
    const by = ev.deltaY * unit;
    if (window === top) window.ipc.postMessage(String(by));
    else parent.postMessage(by, '*');
  }, { passive: true });
})()";

struct View {
    rg: u64,
    tab: u64,
    wv: Result<WebView, String>,
    shared: Arc<Mutex<Shared>>,
    loaded: String,
    loading: bool,
    bounds: Option<(i32, i32, u32, u32)>,
    visible: bool,
}

struct Want {
    rg: u64,
    tab: u64,
    rect: egui::Rect,
    layer: egui::LayerId,
}

#[derive(Default)]
struct Win {
    views: Vec<View>,
    context: Option<WebContext>,
    wants: Vec<Want>,
    ops: Vec<(u64, u64, Op)>,
    embeds: Vec<EmbedView>,
    embed_wants: Vec<EmbedWant>,
    frame: u64,
    egui_focus: bool,
}

thread_local! {
    static WIN: RefCell<Win> = RefCell::new(Win::default());
}

enum Status {
    NoView,
    Ready,
    Failed(String),
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, i: usize) {
    let t = &state.tabs.tabs[i];
    let tab = t.id;
    let url = t.web.as_ref().map(|w| w.url.clone()).unwrap_or_default();
    let rg = state.runtime_gen;
    let (status, loading) =
        WIN.with(
            |w| match w.borrow().views.iter().find(|v| v.rg == rg && v.tab == tab) {
                None => (Status::NoView, false),
                Some(v) => (
                    v.wv.as_ref()
                        .map_or_else(|e| Status::Failed(e.clone()), |_| Status::Ready),
                    v.loading,
                ),
            },
        );
    let ready = matches!(status, Status::Ready);
    let mut out: Vec<Command> = Vec::new();
    let web = |op| Command::Web { tab, op };
    let op = |o| WIN.with(|w| w.borrow_mut().ops.push((rg, tab, o)));

    ui.horizontal(|ui| {
        for (icon, name, o) in [
            (Icon::Left, tr("Back"), Op::Back),
            (Icon::Right, tr("Forward"), Op::Forward),
            (Icon::Reset, tr("Reload"), Op::Reload),
        ] {
            if ui
                .add_enabled_ui(ready, |ui| {
                    crate::icons::flat_button(ui, icon, name).on_hover_text(name)
                })
                .inner
                .clicked()
            {
                op(o);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let has_url = !url.is_empty();
            if ui
                .add_enabled_ui(has_url, |ui| {
                    crate::icons::flat_button(ui, Icon::External, tr("Open in system browser"))
                        .on_hover_text(tr("Open in system browser"))
                })
                .inner
                .clicked()
            {
                out.push(web(WebOp::External));
            }
            if loading {
                ui.label(RichText::new(tr("Loading...")).weak());
            }
            let edit = Id::NULL.with(("web_address", state.runtime_gen, tab));
            let buf = edit.with("text");
            let mut text = if ui.memory(|m| m.has_focus(edit)) {
                ui.data(|d| d.get_temp::<String>(buf))
                    .unwrap_or_else(|| url.clone())
            } else {
                url.clone()
            };
            let r = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .id(edit)
                    .hint_text(tr("Web address"))
                    .desired_width(ui.available_width()),
            );
            if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(buf, text.clone()));
            } else {
                ui.data_mut(|d| d.remove::<String>(buf));
            }
            if r.lost_focus()
                && ui.input(|inp| inp.key_pressed(egui::Key::Enter))
                && !text.trim().is_empty()
            {
                out.push(web(WebOp::Open(text)));
            }
            let first = edit.with("focused");
            if !has_url && !ui.data(|d| d.get_temp::<bool>(first).unwrap_or(false)) {
                r.request_focus();
                ui.data_mut(|d| d.insert_temp(first, true));
            }
        });
    });
    ui.separator();

    let area = ui.available_rect_before_wrap();
    let root = ui.ctx().viewport_id() == egui::ViewportId::ROOT;
    let waiting = matches!(status, Status::NoView) && is_web_url(&url);
    if (ready || waiting) && root {
        let want = Want {
            rg,
            tab,
            rect: area,
            layer: ui.layer_id(),
        };
        WIN.with(|w| w.borrow_mut().wants.push(want));
    }
    if ready && root {
        ui.allocate_rect(area, egui::Sense::hover());
    } else {
        ui.vertical_centered(|ui| {
            ui.set_max_width(460.0);
            ui.add_space((ui.available_height() * 0.18).min(120.0));
            let button = |ui: &mut egui::Ui, label: &str| {
                ui.add_sized([260.0, 28.0], egui::Button::new(label))
            };
            if !root && is_web_url(&url) {
                ui.label(RichText::new(tr("This page shows in the main window")).heading());
                ui.add_space(10.0);
                if button(ui, tr("Move to main window")).clicked() {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(Id::NULL.with("web_to_main"), tab));
                }
            } else if let Status::Failed(why) = &status {
                ui.label(RichText::new(tr("The browser could not start")).heading());
                ui.add_space(4.0);
                ui.label(RichText::new(why).weak());
                ui.label(
                    RichText::new(tr(
                        "It needs the WebView2 runtime (part of Windows 11 and of Edge).",
                    ))
                    .weak(),
                );
                ui.add_space(10.0);
                let retry = button(ui, tr("Retry"));
                if ui.memory(|m| m.focused().is_none()) {
                    retry.request_focus();
                }
                if retry.clicked() {
                    op(Op::Retry);
                }
                if button(ui, tr("Open in system browser")).clicked() {
                    out.push(web(WebOp::External));
                }
                if button(ui, tr("Close tab")).clicked() {
                    out.push(Command::CloseTab(i));
                }
            } else if waiting {
                ui.label(RichText::new(tr("Starting browser...")).heading());
                ui.add_space(4.0);
                ui.label(RichText::new(&url).weak());
            } else {
                ui.label(RichText::new(tr("Browser tab")).heading());
                ui.add_space(4.0);
                ui.label(RichText::new(tr("Type a web address and press Enter.")).weak());
                if !state.config.web_recent.is_empty() {
                    ui.add_space(14.0);
                    ui.label(RichText::new(tr("Recent")).weak());
                    for u in &state.config.web_recent {
                        if ui.link(u).clicked() {
                            out.push(web(WebOp::Open(u.clone())));
                        }
                    }
                }
            }
        });
    }
    state.commands.extend(out);
}

pub fn end_frame(frame: &eframe::Frame, ctx: &egui::Context, st: &mut AppState) {
    WIN.with(|w| w.borrow_mut().run(frame, ctx, st));
}

impl Win {
    fn run(&mut self, frame: &eframe::Frame, ctx: &egui::Context, st: &mut AppState) {
        let wants = std::mem::take(&mut self.wants);
        let rg = st.runtime_gen;
        self.views.retain(|v| {
            v.rg == rg
                && st
                    .tabs
                    .tabs
                    .iter()
                    .any(|t| t.id == v.tab && t.web.is_some())
        });
        for (g, tab, op) in std::mem::take(&mut self.ops) {
            let Some(i) = self.views.iter().position(|v| v.rg == g && v.tab == tab) else {
                continue;
            };
            let r = match (&self.views[i].wv, op) {
                (Err(_), Op::Retry) => {
                    self.views.remove(i);
                    ctx.request_repaint();
                    Ok(())
                }
                (Ok(wv), Op::Back) => wv.evaluate_script("history.back()"),
                (Ok(wv), Op::Forward) => wv.evaluate_script("history.forward()"),
                (Ok(wv), Op::Reload) => wv.reload(),
                _ => Ok(()),
            };
            if let Err(e) = r {
                st.status
                    .error(fill(tr("Browser: {error}"), &[("error", &e.to_string())]));
            }
        }
        let mut retry = Vec::new();
        for v in &mut self.views {
            let Some(w) = st
                .tabs
                .tabs
                .iter_mut()
                .find(|t| t.id == v.tab)
                .and_then(|t| t.web.as_mut())
            else {
                continue;
            };
            let s = std::mem::take(
                &mut *v
                    .shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
            if let Some(u) = s.url {
                v.loaded = u.clone();
                w.url = u;
            }
            if let Some(t) = s.title {
                w.title = t;
            }
            if let Some(l) = s.loading {
                v.loading = l;
            }
            if let Some(u) = s.popup {
                w.url = u;
            }
            if v.wv.is_err() && v.loaded != w.url {
                retry.push(v.tab);
            }
        }
        if !retry.is_empty() {
            self.views
                .retain(|v| !(v.wv.is_err() && retry.contains(&v.tab)));
            ctx.request_repaint();
        }
        for want in &wants {
            if !self
                .views
                .iter()
                .any(|v| v.rg == want.rg && v.tab == want.tab)
            {
                self.create(frame, ctx, st, want);
            }
        }
        let focus_in_egui = ctx.memory(|m| m.focused().is_some());
        let take_focus =
            (focus_in_egui && !self.egui_focus) || ctx.input(|i| i.pointer.any_pressed());
        self.egui_focus = focus_in_egui;
        let ppp = ctx.pixels_per_point();
        for v in &mut self.views {
            let Ok(wv) = &v.wv else { continue };
            let mine = wants.iter().find(|w| w.rg == v.rg && w.tab == v.tab);
            let url = st
                .tabs
                .tabs
                .iter()
                .find(|t| t.id == v.tab)
                .and_then(|t| t.web.as_ref())
                .map(|w| w.url.clone())
                .unwrap_or_default();
            if is_web_url(&url) && url != v.loaded {
                v.loaded = url.clone();
                v.loading = true;
                if let Err(e) = wv.load_url(&url) {
                    v.loading = false;
                    st.status
                        .error(fill(tr("Browser: {error}"), &[("error", &e.to_string())]));
                }
            }
            let show = mine.is_some_and(|w| !covered(ctx, w.layer, w.rect));
            if let Some(w) = mine.filter(|_| show) {
                let (x, y, cw, ch) = crate::webtab::child_bounds(
                    w.rect,
                    ctx.layer_transform_to_global(w.layer),
                    ppp,
                );
                if v.bounds != Some((x, y, cw, ch)) {
                    v.bounds = Some((x, y, cw, ch));
                    let r = wry::Rect {
                        position: PhysicalPosition::new(x, y).into(),
                        size: PhysicalSize::new(cw, ch).into(),
                    };
                    if let Err(e) = wv.set_bounds(r) {
                        st.status
                            .error(fill(tr("Browser: {error}"), &[("error", &e.to_string())]));
                    }
                }
            }
            if show != v.visible {
                v.visible = show;
                if let Err(e) = wv.set_visible(show) {
                    st.status
                        .error(fill(tr("Browser: {error}"), &[("error", &e.to_string())]));
                }
            }
            if take_focus && v.visible {
                let _ = wv.focus_parent();
            }
        }
        self.run_embeds(frame, ctx, st, take_focus);
    }

    fn build(
        &mut self,
        frame: &eframe::Frame,
        ctx: &egui::Context,
        data_dir: &Path,
        url: &str,
        embed: bool,
    ) -> (wry::Result<WebView>, Arc<Mutex<Shared>>) {
        let shared = Arc::<Mutex<Shared>>::default();
        let put = |s: &Arc<Mutex<Shared>>, ctx: &egui::Context, f: Box<dyn FnOnce(&mut Shared)>| {
            f(&mut s.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
            ctx.request_repaint();
        };
        let (s1, s2, s3, c1, c2, c3) = (
            shared.clone(),
            shared.clone(),
            shared.clone(),
            ctx.clone(),
            ctx.clone(),
            ctx.clone(),
        );
        let context = self
            .context
            .get_or_insert_with(|| WebContext::new(Some(data_dir.join("0"))));
        let mut b = WebViewBuilder::new_with_web_context(context)
            .with_url(url)
            .with_visible(false)
            .with_focused(false)
            .with_navigation_handler(|u| is_web_url(&u) || u == "about:blank")
            .with_new_window_req_handler(move |u, _| {
                if is_web_url(&u) {
                    put(&s1, &c1, Box::new(move |s| s.popup = Some(u)));
                }
                NewWindowResponse::Deny
            })
            .with_document_title_changed_handler(move |t| {
                put(&s2, &c2, Box::new(move |s| s.title = Some(t)));
            })
            .with_on_page_load_handler(move |ev, u| {
                put(
                    &s3,
                    &c3,
                    Box::new(move |s| {
                        if is_web_url(&u) {
                            s.url = Some(u);
                        }
                        s.loading = Some(matches!(ev, PageLoadEvent::Started));
                    }),
                );
            });
        if embed && wants_origin(url) {
            let page = framed(url).into_bytes();
            b = b
                .with_url(FRAME_URL)
                .with_navigation_handler(|u| u.starts_with("embed:") || is_web_url(&u))
                .with_custom_protocol("embed".into(), move |_, _| {
                    let mut r = wry::http::Response::new(page.clone().into());
                    let html = wry::http::HeaderValue::from_static("text/html; charset=utf-8");
                    r.headers_mut().insert("content-type", html);
                    r
                });
        }
        if embed {
            let (s4, c4) = (shared.clone(), ctx.clone());
            b = b
                .with_autoplay(false)
                .with_download_started_handler(|_, _| false)
                .with_initialization_script_for_main_only(WHEEL, !wants_origin(url))
                .with_ipc_handler(move |m| {
                    let by = m.body().parse::<f32>().ok().filter(|v| v.is_finite());
                    if let Some(by) = by {
                        let by = by.clamp(-500.0, 500.0);
                        put(&s4, &c4, Box::new(move |s| s.wheel += by));
                    }
                });
        }
        (b.build_as_child(frame), shared)
    }
    fn run_embeds(
        &mut self,
        frame: &eframe::Frame,
        ctx: &egui::Context,
        st: &mut AppState,
        take_focus: bool,
    ) {
        self.frame += 1;
        let wants = std::mem::take(&mut self.embed_wants);
        let rg = st.runtime_gen;
        self.embeds.retain_mut(|v| {
            let k = &v.key;
            let Some(t) = st.tabs.tabs.iter().find(|t| t.id == k.tab && k.rg == rg) else {
                return false;
            };
            match st.docs.get(&t.path) {
                Some(d) if t.path == k.note && d.version != v.text => {
                    v.text = d.version;
                    d.text
                        .contains(k.url.split(['?', '&', '#']).next().unwrap_or(&k.url))
                }
                _ => true,
            }
        });
        for w in &wants {
            if self.embeds.iter().any(|v| v.key == w.key) {
                continue;
            }
            let (built, shared) = self.build(frame, ctx, st.web.data_dir(), &w.key.url, true);
            self.embeds.push(EmbedView {
                key: w.key.clone(),
                wv: built.map_err(|e| e.to_string()),
                shared,
                placed: None,
                zoom: 1.0,
                visible: false,
                seen: self.frame,
                text: 0,
            });
            ctx.request_repaint();
        }
        let ppp = ctx.pixels_per_point();
        for v in &mut self.embeds {
            let s = std::mem::take(
                &mut *v
                    .shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
            if let Some(url) = s.popup {
                st.commands.push(Command::OpenWeb { url, new_tab: true });
            }
            let Ok(wv) = &v.wv else { continue };
            let want = wants.iter().find(|w| w.key == v.key);
            let place = want
                .filter(|w| !covered(ctx, w.layer, w.rect.intersect(w.clip)))
                .and_then(|w| placed(w.rect, w.clip, ctx.layer_transform_to_global(w.layer), ppp));
            if want.is_some() {
                v.seen = self.frame;
            }
            if s.wheel != 0.0
                && place.is_some()
                && let Some(t) = st.tabs.tabs.iter_mut().find(|t| t.id == v.key.tab)
            {
                let p = &mut t.preview_scroll;
                p.force =
                    Some((p.offset + s.wheel).clamp(0.0, (p.content_h - p.viewport_h).max(0.0)));
                p.user_scrolled = true;
                p.touched = true;
                ctx.request_repaint();
            }
            let mut result = Ok(());
            if let Some(at) = place.filter(|p| v.placed != Some(*p)) {
                v.placed = Some(at);
                move_embed(wv, at);
            }
            let zoom = ctx.zoom_factor();
            if place.is_some() && v.zoom != zoom {
                v.zoom = zoom;
                result = wv.zoom(f64::from(zoom));
            }
            if v.visible != place.is_some() {
                v.visible = place.is_some();
                result = result.and(wv.set_visible(v.visible));
            }
            if let Err(e) = result {
                st.status
                    .error(fill(tr("Browser: {error}"), &[("error", &e.to_string())]));
            }
            if take_focus && v.visible {
                let _ = wv.focus_parent();
            }
        }
        while self.embeds.len() > MAX_EMBEDS {
            let old = self
                .embeds
                .iter()
                .enumerate()
                .filter(|(_, v)| v.seen != self.frame);
            let Some(i) = old.min_by_key(|(_, v)| v.seen).map(|(i, _)| i) else {
                break;
            };
            self.embeds.remove(i);
        }
    }

    fn create(
        &mut self,
        frame: &eframe::Frame,
        ctx: &egui::Context,
        st: &mut AppState,
        want: &Want,
    ) {
        let Some(url) = st
            .tabs
            .tabs
            .iter()
            .find(|t| t.id == want.tab)
            .and_then(|t| t.web.as_ref())
            .map(|w| w.url.clone())
            .filter(|u| is_web_url(u))
        else {
            return;
        };
        let (built, shared) = self.build(frame, ctx, st.web.data_dir(), &url, false);
        let wv = built.map_err(|e| {
            st.status
                .error(fill(tr("Browser: {error}"), &[("error", &e.to_string())]));
            e.to_string()
        });
        self.views.push(View {
            rg: want.rg,
            tab: want.tab,
            wv,
            shared,
            loaded: url,
            loading: true,
            bounds: None,
            visible: false,
        });
        ctx.request_repaint();
    }
}

fn covered(ctx: &egui::Context, layer: egui::LayerId, rect: egui::Rect) -> bool {
    ctx.memory(|m| {
        m.layer_ids().any(|l| {
            l != layer
                && l.order != egui::Order::Background
                && m.areas().is_visible(&l)
                && m.area_rect(l.id).is_some_and(|r| r.intersects(rect))
        })
    })
}

impl Inline {
    pub fn new(ui: &egui::Ui, state: &AppState, path: &Path, tab: u64) -> Option<Inline> {
        if ui.ctx().viewport_id() != egui::ViewportId::ROOT {
            return None;
        }
        WIN.with(|w| w.borrow_mut().embed_wants.retain(|e| e.key.tab != tab));
        Some(Inline {
            rg: state.runtime_gen,
            tab,
            trusted: state.config.remote_trusted(&state.dirs, path),
            shown: state.web.shown.clone(),
        })
    }

    pub fn allows(&self, note: &Path, url: &str, transcluded: bool) -> bool {
        (self.trusted && !transcluded) || self.shown.iter().any(|(n, u)| n == note && u == url)
    }

    pub fn show(&self, ui: &mut egui::Ui, rect: egui::Rect, note: &Path, url: &str) -> bool {
        let failed = WIN.with(|w| {
            let mut w = w.borrow_mut();
            let mut key = EmbedKey {
                rg: self.rg,
                tab: self.tab,
                note: note.to_path_buf(),
                url: url.to_string(),
                nth: 0,
            };
            while w.embed_wants.iter().any(|e| e.key == key) {
                key.nth += 1;
            }
            let v = w.embeds.iter().find(|v| v.key == key);
            let failed = v.and_then(|v| v.wv.as_ref().err().cloned());
            w.embed_wants.push(EmbedWant {
                key,
                rect,
                clip: ui.clip_rect(),
                layer: ui.layer_id(),
            });
            failed
        });
        let host = iron_sheets_md::url_host(url);
        let text = failed.as_ref().map_or_else(
            || host.to_string(),
            |_| tr("The browser could not start").to_string(),
        );
        let color = ui.visuals().weak_text_color();
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter_at(rect).text(
            rect.center(),
            egui::Align2::CENTER_BOTTOM,
            text,
            font,
            color,
        );
        let Some(why) = failed else { return false };
        let at = egui::Rect::from_center_size(
            rect.center() + egui::vec2(0.0, 18.0),
            egui::vec2(200.0, 24.0),
        );
        ui.put(at, egui::Button::new(tr("Open in system browser")))
            .on_hover_text(why)
            .clicked()
    }
}

fn wants_origin(url: &str) -> bool {
    let host = iron_sheets_md::url_host(url).to_ascii_lowercase();
    ["youtube.com", "youtube-nocookie.com"].iter().any(|d| {
        host.strip_suffix(d)
            .is_some_and(|h| h.is_empty() || h.ends_with('.'))
    })
}

fn framed(url: &str) -> String {
    let src = url
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;");
    format!(
        "<!doctype html><style>html,body,iframe{{margin:0;border:0;width:100%;height:100%;display:block;overflow:hidden}}</style>\
         <script>addEventListener('message',e=>{{if(typeof e.data==='number')window.ipc.postMessage(String(e.data))}})</script>\
         <iframe allow=\"fullscreen; encrypted-media; picture-in-picture\" allowfullscreen src=\"{src}\"></iframe>"
    )
}

fn placed(
    rect: egui::Rect,
    clip: egui::Rect,
    to_global: Option<egui::emath::TSTransform>,
    ppp: f32,
) -> Option<Placed> {
    let seen = rect.intersect(clip);
    if !seen.is_positive() {
        return None;
    }
    let px = |r| {
        let (x, y, w, h) = crate::webtab::child_bounds(r, to_global, ppp);
        [x, y, w as i32, h as i32]
    };
    let (s, r) = (px(seen), px(rect));
    let (left, top) = (r[0] - s[0], r[1] - s[1]);
    Some((s, [left, top, left + r[2], top + r[3]]))
}

fn move_embed(wv: &WebView, (seen, page): Placed) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};
    use wry::WebViewExtWindows;
    let c = wv.controller();
    let (mut window, mut bounds) = (Default::default(), Default::default());
    // SAFETY: both calls write into the local values behind the pointers.
    let known = unsafe { c.ParentWindow(&mut window).is_ok() && c.Bounds(&mut bounds).is_ok() };
    if !known {
        return;
    }
    let [x, y, w, h] = seen;
    [bounds.left, bounds.top, bounds.right, bounds.bottom] = page;
    // SAFETY: the window belongs to the live web view, both calls take plain numbers.
    unsafe {
        SetWindowPos(
            window.0,
            std::ptr::null_mut(),
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let _ = c.SetBounds(bounds);
    }
}

#[cfg(test)]
mod tests {
    use super::{framed, placed, wants_origin};
    use egui::{Rect, pos2, vec2};

    #[test]
    fn only_youtube_gets_an_origin() {
        assert!(wants_origin("https://www.youtube.com/embed/x"));
        assert!(wants_origin("https://youtube-nocookie.com/embed/x"));
        assert!(!wants_origin("https://notyoutube.com/embed/x"));
        assert!(!wants_origin("https://example.org/?youtube.com"));
    }

    #[test]
    fn an_address_cannot_leave_its_attribute() {
        let page = framed("https://youtube.com/embed/x?a=1&b=\"><script>1</script>");
        assert!(page.contains("a=1&amp;b=&quot;>&lt;script>1&lt;/script>\"></iframe>"));
    }

    #[test]
    fn a_page_half_scrolled_out_is_cut_at_the_edge_and_keeps_its_size() {
        let clip = Rect::from_min_max(pos2(100.0, 50.0), pos2(500.0, 400.0));
        let at = |y: f32| Rect::from_min_size(pos2(120.0, y), vec2(200.0, 100.0));
        assert_eq!(
            placed(at(60.0), clip, None, 1.0),
            Some(([120, 60, 200, 100], [0, 0, 200, 100]))
        );
        assert_eq!(
            placed(at(10.0), clip, None, 2.0),
            Some(([240, 100, 400, 120], [0, -80, 400, 120])),
            "over the top edge"
        );
        assert_eq!(
            placed(at(370.0), clip, None, 1.0),
            Some(([120, 370, 200, 30], [0, 0, 200, 100])),
            "over the bottom edge"
        );
        assert_eq!(placed(at(-60.0), clip, None, 1.0), None);
        assert_eq!(placed(at(400.0), clip, None, 1.0), None);
    }
}
