use super::markdown::{MarkdownPreview, percent_decode};
use crate::command::Command;
use crate::scrollsync::PaneScroll;
use crate::state::AppState;
use egui::{Context, Key, Rect, vec2};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::PagePreview;
use iron_sheets_md::model::LinkTarget;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SIZE: egui::Vec2 = vec2(520.0, 360.0);
const GRACE: Duration = Duration::from_millis(250);
const DELAY: Duration = Duration::from_millis(350);
const POLL: Duration = Duration::from_millis(60);
const GIVE_UP: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkHover {
    pub note: String,
    pub heading: Option<String>,
    pub from: PathBuf,
    pub rect: Rect,
}

impl LinkHover {
    fn same(&self, o: &LinkHover) -> bool {
        (&self.note, &self.heading, &self.from) == (&o.note, &o.heading, &o.from)
    }
}

pub fn internal_target(t: &LinkTarget) -> Option<(String, Option<String>)> {
    match t {
        LinkTarget::Wiki { note, heading, .. } if !note.is_empty() => {
            Some((note.clone(), heading.clone()))
        }
        LinkTarget::Url(u) => {
            let l = u.to_ascii_lowercase();
            if u.starts_with('#')
                || l.starts_with("http://")
                || l.starts_with("https://")
                || l.starts_with("mailto:")
            {
                return None;
            }
            let (p, frag) = u
                .split_once('#')
                .map_or((u.as_str(), None), |(p, f)| (p, Some(percent_decode(f))));
            let p = percent_decode(p);
            (!p.is_empty()).then(|| (p.strip_suffix(".md").unwrap_or(&p).to_string(), frag))
        }
        _ => None,
    }
}

struct Cur {
    tab: Option<(u64, u64)>,
    hover: LinkHover,
    since: Instant,
    delay: Duration,
    left_at: Option<Instant>,
    path: Option<Option<PathBuf>>,
    text: Option<(String, u64)>,
    goto: Option<String>,
    polled: Option<Instant>,
    rect: Option<Rect>,
}

#[derive(Default)]
pub struct PagePopup {
    pub tree_hover: Option<(LinkHover, u64)>,
    offered: Option<LinkHover>,
    cur: Option<Cur>,
    dismissed: Option<LinkHover>,
    esc: bool,
    preview: MarkdownPreview,
    scroll: PaneScroll,
    child: Option<Box<PagePopup>>,
    depth: u64,
}

impl PagePopup {
    pub fn offer(&mut self, h: LinkHover) {
        self.offered = Some(h);
    }

    pub fn fs_changed(&mut self, path: Option<&Path>) {
        match path {
            Some(p) => self.preview.file_changed(p),
            None => self.preview.files_changed(),
        }
        if let Some(c) = &mut self.child {
            c.fs_changed(path);
        }
    }

    pub fn child(&self) -> Option<&PagePopup> {
        self.child.as_deref()
    }

    fn over(&self, p: egui::Pos2) -> bool {
        self.cur
            .as_ref()
            .and_then(|c| c.rect)
            .is_some_and(|r| r.contains(p))
            || self.child.as_ref().is_some_and(|c| c.over(p))
    }

    fn set_esc(&mut self) {
        match self.child.as_mut() {
            Some(c) if c.is_open() => c.set_esc(),
            _ => self.esc = true,
        }
    }

    pub fn scroll_offset(&self) -> f32 {
        self.scroll.offset
    }

    pub fn take_escape(ctx: &Context, state: &mut AppState) {
        if state.dialogs.current.is_some() {
            return;
        }
        let p = &mut state.ui.page_popup;
        if p.is_open()
            && ctx.input_mut(|i| {
                let n = i.events.len();
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Key {
                            key: Key::Escape,
                            pressed: true,
                            ..
                        }
                    )
                });
                n != i.events.len()
            })
        {
            p.set_esc();
        }
    }

    fn close(&mut self) {
        self.cur = None;
        self.child = None;
        self.preview = MarkdownPreview::default();
        self.scroll = PaneScroll {
            force: Some(0.0),
            ..Default::default()
        };
    }

    pub fn preview_rect(&self) -> (&MarkdownPreview, Option<Rect>) {
        (&self.preview, self.cur.as_ref().and_then(|c| c.rect))
    }

    pub fn is_open(&self) -> bool {
        self.cur.as_ref().is_some_and(|c| c.rect.is_some())
    }

    pub fn show(ctx: &Context, state: &mut AppState) {
        let mut me = std::mem::take(&mut state.ui.page_popup);
        me.run(ctx, state);
        state.ui.page_popup = me;
    }

    fn run(&mut self, ctx: &Context, state: &mut AppState) -> bool {
        let offered = self.offered.take();
        if offered.is_none() && self.cur.is_none() {
            self.dismissed = None;
            return false;
        }
        let tab = state.tabs.active_tab().map(|t| (t.id, t.nav_gen));
        if self.cur.as_ref().is_some_and(|c| c.tab != tab) {
            self.close();
        }
        let mode = state.config.page_preview;
        let ctrl = ctx.input(|i| i.modifiers.command);
        let allowed = mode == PagePreview::Always || (mode == PagePreview::WithCtrl && ctrl);
        if offered.is_none() {
            self.dismissed = None;
        }
        let offer =
            offered.filter(|h| allowed && !self.dismissed.as_ref().is_some_and(|d| d.same(h)));
        let now = Instant::now();
        let over_popup = ctx.pointer_hover_pos().is_some_and(|p| self.over(p));
        match offer {
            Some(h) => match &mut self.cur {
                Some(c) if c.hover.same(&h) => c.left_at = None,
                _ => {
                    self.scroll = PaneScroll {
                        force: Some(0.0),
                        ..Default::default()
                    };
                    self.child = None;
                    let delay = if mode == PagePreview::Always {
                        DELAY
                    } else {
                        Duration::ZERO
                    };
                    self.cur = Some(Cur {
                        tab,
                        goto: h.heading.clone(),
                        hover: h,
                        since: now,
                        delay,
                        left_at: None,
                        path: None,
                        text: None,
                        polled: None,
                        rect: None,
                    });
                }
            },
            None => {
                if let Some(c) = &mut self.cur {
                    c.left_at = if over_popup || state.dialogs.current.is_some() {
                        None
                    } else {
                        Some(c.left_at.unwrap_or(now))
                    };
                }
            }
        }
        if let Some(c) = &self.cur {
            if c.left_at.is_some_and(|t| t.elapsed() >= GRACE) {
                self.close();
                return false;
            }
            if c.left_at.is_some() {
                ctx.request_repaint_after(GRACE);
            }
        }
        if std::mem::take(&mut self.esc) && self.cur.is_some() {
            self.dismissed = self.cur.as_ref().map(|c| c.hover.clone());
            self.close();
            return false;
        }
        let Some(mut c) = self.cur.take() else {
            return false;
        };
        if c.since.elapsed() < c.delay {
            ctx.request_repaint_after(c.delay.saturating_sub(c.since.elapsed()));
            self.cur = Some(c);
            return false;
        }
        self.load(&mut c, ctx, state);
        let (rect, followed) = self.paint(&mut c, ctx, state);
        c.rect = Some(rect);
        self.cur = Some(c);
        let followed = followed || self.child.as_mut().is_some_and(|ch| ch.run(ctx, state));
        if followed {
            self.dismissed = None;
            self.close();
        }
        followed
    }

    fn load(&mut self, c: &mut Cur, ctx: &Context, state: &mut AppState) {
        if c.path.is_none() {
            let Some(idx) = state.indexer.index().try_read().map(|g| {
                let from = Some(c.hover.from.as_path());
                g.resolve(&c.hover.note, from)
                    .and_then(|id| g.get(id).map(|m| m.path.clone()))
                    .or_else(|| g.resolve_file(&c.hover.note, from))
            }) else {
                ctx.request_repaint_after(Duration::from_millis(30));
                return;
            };
            if idx.is_none() && (state.indexer.partial() || state.indexer.status().scanning) {
                ctx.request_repaint_after(POLL);
                return;
            }
            c.path = Some(idx);
        }
        let Some(Some(path)) = &c.path else { return };
        let source = typ_source(state, path);
        if FileKind::from_path(path) != FileKind::Markdown && !source {
            return;
        }
        let shown = |t: &str| match source {
            true => super::markdown::embed::typ_source_md(t),
            false => t.to_string(),
        };
        if let Some(d) = state.docs.get(path) {
            if c.text.as_ref().is_none_or(|t| t.1 != d.version) {
                c.text = Some((shown(&d.text), d.version));
            }
        } else if c.text.is_none() {
            if c.polled.is_none() {
                state.docs.prefetch.request(path);
            }
            if c.polled.is_none_or(|t| t.elapsed() >= POLL) {
                c.polled = Some(Instant::now());
                if let Some(l) = state.docs.prefetch.take_checked(path, &state.waker) {
                    let v = iron_sheets_app_core::prefetch::text_hash(&l.text);
                    c.text = Some((shown(&l.text), v));
                    return;
                }
            }
            ctx.request_repaint_after(POLL);
        }
    }

    fn paint(&mut self, c: &mut Cur, ctx: &Context, state: &mut AppState) -> (Rect, bool) {
        let screen = ctx.content_rect();
        let a = c.hover.rect;
        let mut pos = egui::pos2(a.min.x, a.max.y + 2.0);
        if pos.y + SIZE.y + 12.0 > screen.max.y && a.min.y - SIZE.y - 14.0 > screen.min.y {
            pos.y = a.min.y - SIZE.y - 14.0;
        }
        pos.x = pos.x.min(screen.max.x - SIZE.x - 12.0).max(screen.min.x);
        let order = if state.dialogs.current.is_some() {
            egui::Order::Middle
        } else {
            egui::Order::Tooltip
        };
        let area = egui::Area::new(egui::Id::NULL.with(("page_preview", self.depth)))
            .order(order)
            .fixed_pos(pos);
        let (mut hover, mut followed) = (None, false);
        let out = area.show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_size(SIZE);
                ui.set_max_size(SIZE);
                match (&c.path, &c.text) {
                    (None, _) => {
                        ui.label(tr("Loading..."));
                    }
                    (Some(None), _) => {
                        ui.label(tr("Note not found"));
                    }
                    (Some(Some(p)), _) if FileKind::from_path(p) == FileKind::Image => {
                        super::show_image_file(ui, state, p, None);
                    }
                    #[cfg(feature = "pdf-view")]
                    (Some(Some(p)), _)
                        if !typ_source(state, p) && crate::pdf::is_embedded_pdf(p) =>
                    {
                        let page = c
                            .hover
                            .heading
                            .as_deref()
                            .map(iron_sheets_core::links::parse_pdf_fragment)
                            .and_then(|f| f.page)
                            .unwrap_or(1);
                        page_preview(ui, state, p, page, self.depth);
                    }
                    (Some(Some(p)), _)
                        if FileKind::from_path(p) != FileKind::Markdown
                            && !typ_source(state, p) =>
                    {
                        ui.label(tr("No preview for this file type"));
                    }
                    (Some(Some(p)), Some((text, v))) => {
                        #[cfg(feature = "remote-images")]
                        self.preview
                            .sync_remote(&state.remote_images, &state.config, &state.dirs);
                        let n = state.commands.len();
                        hover = self.preview.show_doc(
                            ui,
                            state,
                            p,
                            0x9A6E + self.depth,
                            Some((text, *v)),
                            &mut self.scroll,
                            false,
                            Some(&mut c.goto),
                        );
                        followed = state.commands[n..].iter().any(|c| {
                            matches!(c, Command::OpenLink { .. } | Command::OpenPath { .. })
                        });
                    }
                    (Some(Some(_)), None) => {
                        ui.label(if c.since.elapsed() > GIVE_UP {
                            tr("Note too large to preview")
                        } else {
                            tr("Loading...")
                        });
                    }
                }
            });
        });
        if let Some(h) = hover {
            let depth = self.depth + 1;
            self.child
                .get_or_insert_with(|| {
                    Box::new(PagePopup {
                        depth,
                        ..Default::default()
                    })
                })
                .offer(h);
        }
        (out.response.rect, followed)
    }
}

fn typ_source(state: &AppState, path: &std::path::Path) -> bool {
    super::markdown::embed::typ_source(
        path,
        state.config.typst_embed == iron_sheets_core::config::TypstEmbed::Source,
    )
}

#[cfg(feature = "pdf-view")]
fn page_preview(
    ui: &mut egui::Ui,
    state: &mut AppState,
    path: &std::path::Path,
    page: usize,
    depth: u64,
) {
    use std::hash::BuildHasher;
    let slot = rustc_hash::FxBuildHasher.hash_one(("hover_page", depth));
    let invert = state.ui.pdf_preview.embed_invert(path);
    let size = ui.available_size();
    match state.ui.pdf_preview.request_embed(
        slot,
        path,
        page,
        Some(size.y),
        size.x,
        invert,
        ui.ctx(),
    ) {
        crate::pdf::PdfEmbedStatus::Ready {
            texture: Some(t),
            size,
            ..
        } => {
            ui.centered_and_justified(|ui| ui.image((t.id(), size)));
        }
        crate::pdf::PdfEmbedStatus::Ready { .. } | crate::pdf::PdfEmbedStatus::Loading => {
            let fill = crate::skeleton::fill(ui, false);
            let area = ui.available_rect_before_wrap();
            crate::skeleton::page(ui, area, 12.0, fill);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
        }
        crate::pdf::PdfEmbedStatus::Encrypted => {
            ui.colored_label(ui.visuals().error_fg_color, tr("Encrypted PDF"));
        }
        crate::pdf::PdfEmbedStatus::Failed(e) => {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LinkTarget::{Tag, Url, Wiki};

    #[test]
    fn internal_targets() {
        let t = |u: &str| internal_target(&Url(u.into()));
        assert_eq!(t("https://x.org"), None);
        assert_eq!(t("#h"), None);
        assert_eq!(
            t("Notes/My%20Note.md#Part"),
            Some(("Notes/My Note".into(), Some("Part".into())))
        );
        assert_eq!(
            internal_target(&Wiki {
                note: "A".into(),
                heading: None,
                block: None
            }),
            Some(("A".into(), None))
        );
        assert_eq!(
            internal_target(&Wiki {
                note: String::new(),
                heading: Some("H".into()),
                block: None
            }),
            None
        );
        assert_eq!(internal_target(&Tag("t".into())), None);
    }
}
