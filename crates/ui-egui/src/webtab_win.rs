use crate::command::Command;
use crate::icons::Icon;
use crate::state::AppState;
use egui::{Id, RichText};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::webview::WebOp;
use iron_sheets_app_core::webview::protocol::is_web_url;
use std::cell::RefCell;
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
}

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
            let s = std::mem::take(&mut *v.shared.lock().unwrap_or_else(|e| e.into_inner()));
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
        let native = ctx
            .input(|i| i.viewport().native_pixels_per_point)
            .unwrap_or_else(|| ctx.pixels_per_point() / ctx.zoom_factor());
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
            let show = mine.is_some_and(|w| !covered(ctx, w));
            if let Some(w) = mine.filter(|_| show) {
                let r = w.rect * native;
                let (x, y) = (r.min.x.round() as i32, r.min.y.round() as i32);
                let (cw, ch) = (
                    r.width().round().max(1.0) as u32,
                    r.height().round().max(1.0) as u32,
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
        let shared = Arc::<Mutex<Shared>>::default();
        let put = |s: &Arc<Mutex<Shared>>, ctx: &egui::Context, f: Box<dyn FnOnce(&mut Shared)>| {
            f(&mut s.lock().unwrap_or_else(|e| e.into_inner()));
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
            .get_or_insert_with(|| WebContext::new(Some(st.web.data_dir().join("0"))));
        let built = WebViewBuilder::new_with_web_context(context)
            .with_url(&url)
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
                put(&s2, &c2, Box::new(move |s| s.title = Some(t)))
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
                )
            })
            .build_as_child(frame);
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

fn covered(ctx: &egui::Context, w: &Want) -> bool {
    ctx.memory(|m| {
        m.layer_ids().any(|l| {
            l != w.layer
                && l.order != egui::Order::Background
                && m.areas().is_visible(&l)
                && m.area_rect(l.id).is_some_and(|r| r.intersects(w.rect))
        })
    })
}
