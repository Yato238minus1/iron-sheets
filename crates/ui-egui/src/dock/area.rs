use super::drag::{AreaFrame, GroupFrame, Zone};
use super::look::{self, BAR_H, BAR_INSET, CLOSE_W, Look, TAB_GAP, TITLE_PAD, TabLook};
use super::{Dock, Strip};
use crate::command::Command;
use crate::icons::Icon;
use crate::state::{AppState, SidebarView};
use crate::theme::{RowKind, row_text_color, tokens};
use egui::{
    Align, CursorIcon, EventFilter, FontId, Galley, Id, Key, Rect, Role, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, ViewportId, WidgetInfo, pos2, vec2,
};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::layout::{
    Area, DockOp, Group, GroupId, Node, Place, Side, SplitId, TabId, is_view,
};
use std::sync::Arc;

const SEAM: f32 = 1.0;
const SEAM_GRAB: f32 = 4.0;
const SEAM_STEP: f32 = 24.0;
const MIN_PANE: f32 = 80.0;
const CLUSTER_GAP: f32 = 2.0;
const CONTROLS_GAP: f32 = 4.0;
const COMPACT_SPARE: f32 = 200.0;
const LINK_W: f32 = 16.0;

struct Pane {
    group: Group,
    rect: Rect,
}

struct Seam {
    split: SplitId,
    vertical: bool,
    line: Rect,
    whole: Rect,
}

fn cut_at(r: Rect, vertical: bool, fraction: f32) -> f32 {
    let len = (if vertical { r.height() } else { r.width() } - SEAM).max(0.0);
    let min = MIN_PANE.min(len / 2.0);
    (len * fraction).clamp(min, len - min).round()
}

fn cut(r: Rect, vertical: bool, fraction: f32) -> (Rect, Rect, Rect) {
    let at = cut_at(r, vertical, fraction);
    if vertical {
        let y = r.top() + at;
        (
            r.with_max_y(y),
            Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + SEAM)),
            r.with_min_y(y + SEAM),
        )
    } else {
        let x = r.left() + at;
        (
            r.with_max_x(x),
            Rect::from_min_max(pos2(x, r.top()), pos2(x + SEAM, r.bottom())),
            r.with_min_x(x + SEAM),
        )
    }
}

fn arrange(node: &Node, rect: Rect, panes: &mut Vec<Pane>, seams: &mut Vec<Seam>) {
    match node {
        Node::Group(group) => panes.push(Pane {
            group: group.clone(),
            rect,
        }),
        Node::Split {
            id,
            vertical,
            fraction,
            a,
            b,
        } => {
            let (first, line, second) = cut(rect, *vertical, *fraction);
            seams.push(Seam {
                split: *id,
                vertical: *vertical,
                line,
                whole: rect,
            });
            arrange(a, first, panes, seams);
            arrange(b, second, panes, seams);
        }
    }
}

struct Title {
    tab: TabId,
    name: String,
    unsaved: bool,
    stuck: bool,
    shared: bool,
    galley: Arc<Galley>,
    width: f32,
}

pub(super) fn name_of(state: &AppState, tab: TabId) -> String {
    if let Some(v) = SidebarView::from_tab_id(tab) {
        return crate::sidebar::label(v).to_string();
    }
    if crate::sidebar::trees::is_tree(tab) {
        return crate::sidebar::trees::title(tab);
    }
    state
        .tabs
        .tabs
        .iter()
        .find(|t| t.id == tab)
        .map(|t| crate::tab_ui::shown_title(state, t).into_owned())
        .unwrap_or_default()
}

pub(super) fn shown_name_of(state: &AppState, tab: TabId) -> String {
    let name = name_of(state, tab);
    let file = state
        .tabs
        .tabs
        .iter()
        .any(|t| t.id == tab && t.web.is_none() && t.term.is_none() && t.pane.is_none());
    if file {
        crate::sidebar::files::shown_name(&name, &state.config.tree_hide_exts).to_string()
    } else {
        name
    }
}

fn title(ui: &Ui, state: &AppState, tab: TabId, font: &FontId) -> Title {
    let name = name_of(state, tab);
    let shown = shown_name_of(state, tab);
    let mut shown = std::borrow::Cow::Borrowed(shown.as_str());
    let note = state.tabs.tabs.iter().find(|t| t.id == tab);
    let doc = note
        .filter(|t| !t.is_empty())
        .and_then(|t| state.docs.get(&t.path));
    let (unsaved, stuck) = doc.map_or((false, false), |d| (d.is_dirty(), d.is_stuck()));
    if stuck || unsaved {
        shown = format!("{shown} {}", if stuck { '!' } else { '*' }).into();
    }
    #[cfg(feature = "collab")]
    let shared = note.is_some_and(|t| crate::collab::session_of(state, &t.path).is_some());
    #[cfg(not(feature = "collab"))]
    let shared = false;
    let galley = crate::elide::title_galley(
        ui.painter(),
        &shown,
        (font.size * tokens::TAB_TITLE_EM).round(),
        state.ui.theme.generation,
        font,
    );
    let link = if shared { LINK_W } else { 0.0 };
    let width = (TITLE_PAD + galley.size().x + link + CLOSE_W).ceil();
    Title {
        tab,
        name,
        unsaved,
        stuck,
        shared,
        galley,
        width,
    }
}

fn show_tab(ui: &mut Ui, state: &mut AppState, tab: TabId) {
    if let Some(v) = SidebarView::from_tab_id(tab) {
        crate::sidebar::show_view(ui, state, v);
    } else if crate::sidebar::trees::is_tree(tab) {
        crate::sidebar::trees::show(ui, state, tab);
    } else if let Some(i) = state.tabs.tabs.iter().position(|t| t.id == tab) {
        if state.tabs.active == Some(i) {
            crate::tab_ui::show_content(ui, state);
        } else {
            crate::tab_ui::show_passive(ui, state, i);
        }
    }
}

fn scroll_into(scroll: f32, (left, width): (f32, f32), room: f32) -> f32 {
    if left < scroll || width > room {
        left
    } else {
        scroll.max(left + width - room)
    }
}

fn full_controls_w(ui: &Ui) -> f32 {
    5.0 * crate::icons::tab_width(ui) + CLUSTER_GAP + crate::tab_ui::SYNC_GAP + 2.0
}

fn controls_ui(ui: &mut Ui, rect: Rect, bar: Rect) -> Ui {
    let mut c = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    c.shrink_clip_rect(rect.intersect(bar));
    c.spacing_mut().interact_size.y = (BAR_H - 4.0).min(ui.spacing().interact_size.y);
    c
}

pub(crate) fn tab_button_id(tab: TabId) -> Id {
    Id::NULL.with(("dock_tab_button", tab))
}

impl Dock {
    pub(super) fn show_area(&mut self, ui: &mut Ui, state: &mut AppState, area: Area) {
        let rect = ui.available_rect_before_wrap();
        let viewport = ui.ctx().viewport_id();
        let (mut panes, mut seams) = (Vec::new(), Vec::new());
        if let Some(root) = self.layout.root(area) {
            arrange(root, rect, &mut panes, &mut seams);
        }
        self.frames.areas.push(AreaFrame {
            area,
            viewport,
            rect: ui.max_rect(),
            groups: panes.len(),
        });
        let look = look::look(ui.style(), state.ui.theme.high_contrast, area.is_sidebar());
        for pane in &panes {
            let lone_view = matches!(pane.group.tabs(), [t] if is_view(*t));
            if area == Area::Left && panes.len() == 1 && lone_view {
                self.show_plain(ui, state, area, pane);
            } else {
                self.show_pane(ui, state, area, pane, &look);
            }
        }
        for s in &seams {
            self.show_seam(ui, s, &look);
        }
        if panes.is_empty() {
            ui.weak(tr("Drag a view here, or pick one above"));
        }
        ui.advance_cursor_after_rect(rect);
    }

    fn body_ui(ui: &mut Ui, tab: TabId, rect: Rect, clip: Rect) -> Ui {
        let mut body = ui.new_child(
            UiBuilder::new()
                .scope_id(Id::NULL.with(("dock_tab", tab)))
                .max_rect(rect)
                .layout(egui::Layout::top_down(Align::Min))
                .accessibility_role(Role::TabPanel),
        );
        body.shrink_clip_rect(clip);
        body
    }

    fn show_plain(&mut self, ui: &mut Ui, state: &mut AppState, area: Area, pane: &Pane) {
        self.frames.groups.push(GroupFrame {
            area,
            group: pane.group.id,
            viewport: ui.ctx().viewport_id(),
            rect: ui.max_rect(),
            bar: None,
            tabs: Vec::new(),
        });
        if let Some(tab) = pane.group.shown() {
            show_tab(
                &mut Self::body_ui(ui, tab, pane.rect, pane.rect),
                state,
                tab,
            );
        }
    }

    fn show_pane(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        area: Area,
        pane: &Pane,
        look: &Look,
    ) {
        let Pane { group, rect } = pane;
        let bar = rect.with_max_y(rect.top() + BAR_H);
        let body = rect.with_min_y(bar.bottom());
        ui.painter()
            .rect_filled(bar, look::bar_rounding(), look.bar);
        ui.painter()
            .rect_filled(body, look::body_rounding(), look.body);
        let tabs = self.show_bar(ui, state, area, group, bar, look);
        self.frames.groups.push(GroupFrame {
            area,
            group: group.id,
            viewport: ui.ctx().viewport_id(),
            rect: *rect,
            bar: Some(bar),
            tabs,
        });
        if let Some(tab) = group.shown() {
            let mut inner = Self::body_ui(ui, tab, body - look.margin, body);
            show_tab(&mut inner, state, tab);
            if ui.rect_contains_pointer(body) && ui.input(|i| i.pointer.any_click()) {
                self.clicked = Some(tab);
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn show_bar(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        area: Area,
        group: &Group,
        bar: Rect,
        look: &Look,
    ) -> Vec<Rect> {
        let mut out = Vec::new();
        let shown = group.shown();
        let note = shown.and_then(|id| state.tabs.tabs.iter().position(|t| t.id == id));
        let font = egui::TextStyle::Button.resolve(ui.style());
        let titles: Vec<Title> = group
            .tabs()
            .iter()
            .map(|t| title(ui, state, *t, &font))
            .collect();
        let total = titles.iter().map(|t| t.width + TAB_GAP).sum::<f32>() - TAB_GAP;
        let old = self.strips.get(&group.id).cloned().unwrap_or_default();

        let inner = bar.shrink2(vec2(BAR_INSET, 0.0));
        let mut right_w = 0.0;
        if let Some(i) = note {
            let compact = bar.width() < old.left + full_controls_w(ui) + COMPACT_SPARE;
            let mut right = controls_ui(ui, inner.with_min_x(inner.right() - old.right), bar);
            right.spacing_mut().item_spacing.x = CLUSTER_GAP;
            crate::tab_ui::view_controls(&mut right, state, i, compact, &mut out);
            #[cfg(feature = "plugins")]
            if let Some(host) = state
                .modules
                .get::<iron_sheets_app_core::plugins::PluginHost>(
                    iron_sheets_app_core::modules::PLUGINS,
                )
            {
                for (plugin, btn) in
                    host.toolbar_buttons(iron_sheets_app_core::plugins::ToolbarLocation::TabBar)
                {
                    let r = right.add(egui::Button::selectable(btn.active, &btn.label));
                    let r = match &btn.tooltip {
                        Some(tip) => r.on_hover_text(tip),
                        None => r,
                    };
                    if r.clicked() {
                        out.push(Command::Plugin {
                            id: format!("{plugin}/{}", btn.cmd).into(),
                            arg: btn.arg.clone(),
                        });
                    }
                }
            }
            right_w = right.min_rect().width() + 2.0;
        }
        let right_edge = inner.right() - if note.is_some() { old.right } else { 0.0 };
        let mut left = controls_ui(ui, inner.with_max_x(right_edge), bar);
        let lead = area == Area::Main
            && self
                .layout
                .groups_in(Area::Main)
                .first()
                .is_some_and(|g| g.id == group.id);
        if lead && state.config.status_sidebar_button {
            crate::menu::sidebar_button(&mut left, state, &mut out);
        }
        if let Some(i) = note {
            crate::tab_ui::nav_arrows(&mut left, state, i, &mut out);
            crate::tab_ui::new_tab_button(&mut left, state, &mut out);
        }
        let left_end = |left: &Ui| {
            let r = left.min_rect();
            if r.width() > 0.0 {
                r.right() + CONTROLS_GAP
            } else {
                inner.left()
            }
        };
        let controls_w = left_end(&left) - bar.left();
        if total > right_edge - left_end(&left) {
            let items = titles.iter().map(|t| (t.tab, t.name.as_str()));
            if let Some(t) = crate::tab_ui::open_tabs_menu(&mut left, items, shown) {
                self.clicked = Some(t);
            }
        }
        let strip = Rect::from_min_max(
            pos2(left_end(&left).min(right_edge), bar.top()),
            pos2(right_edge, bar.bottom()),
        );

        let steady = (right_w - old.right).abs() < 0.5;
        if !steady {
            ui.ctx().request_repaint();
        }
        let mut scroll = old.scroll;
        if ui.rect_contains_pointer(strip) {
            scroll -= ui.input(|i| i.smooth_scroll_delta.x + i.smooth_scroll_delta.y);
        }
        let focused_tab = titles
            .iter()
            .position(|t| ui.memory(|m| m.has_focus(tab_button_id(t.tab))));
        let reveal = shown
            .filter(|s| old.revealed != Some(*s))
            .and_then(|s| titles.iter().position(|t| t.tab == s))
            .or(focused_tab.filter(|_| old.focused != focused_tab));
        if let Some(k) = reveal {
            let before: f32 = titles[..k].iter().map(|t| t.width + TAB_GAP).sum();
            scroll = scroll_into(scroll, (before, titles[k].width), strip.width());
        }
        scroll = scroll.clamp(0.0, (total - strip.width()).max(0.0));

        let mut tabs_ui = ui.new_child(
            UiBuilder::new()
                .scope_id(Id::NULL.with(("dock_strip", group.id)))
                .max_rect(strip)
                .accessibility_role(Role::TabList),
        );
        tabs_ui.shrink_clip_rect(strip);
        let mut rects = Vec::with_capacity(titles.len());
        let mut x = strip.left() - scroll;
        for t in &titles {
            let r = Rect::from_min_size(pos2(x, bar.top()), vec2(t.width, BAR_H));
            x += t.width + TAB_GAP;
            rects.push(r);
            let is_shown = shown == Some(t.tab);
            self.show_tab_button(&mut tabs_ui, state, (area, group), t, r, is_shown, look);
        }
        if let Some(k) = focused_tab {
            self.tab_keys(ui, state, group, k);
        }
        let free = strip.with_min_x((x - TAB_GAP).max(strip.left()));
        if free.is_positive() {
            self.free_space(&mut tabs_ui, state, group, free, &mut out);
        }
        self.window_zone(ui, area, bar, old.right.max(right_w), &font);
        self.file_drop(ui, state, group.id, &rects, strip, look, &mut out);

        self.strips.insert(
            group.id,
            Strip {
                scroll,
                left: controls_w,
                right: right_w,
                revealed: if steady { shown } else { None },
                focused: focused_tab,
            },
        );
        if let Some(i) = note.filter(|i| !out.is_empty() && state.tabs.active != Some(*i)) {
            out.insert(0, Command::ActivateTab(i));
        }
        state.commands.extend(out);
        rects
    }

    #[allow(clippy::too_many_arguments)]
    fn show_tab_button(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        (area, group): (Area, &Group),
        t: &Title,
        r: Rect,
        is_shown: bool,
        look: &Look,
    ) {
        let id = tab_button_id(t.tab);
        let resp = ui.interact(r, id, Sense::click_and_drag());
        let close_rect = r.with_min_x(r.right() - CLOSE_W);
        let close = ui.interact(close_rect, id.with("close-button"), Sense::click());
        let hot = resp.hovered() || close.hovered();
        let view = SidebarView::from_tab_id(t.tab);
        let note = state.tabs.tabs.iter().position(|x| x.id == t.tab);
        let selected = if note.is_some() {
            state.tabs.active == note
        } else {
            is_shown
        };
        let color = row_text_color(
            ui.visuals(),
            if selected {
                RowKind::Active
            } else {
                RowKind::Normal
            },
            hot && !selected,
        );
        if ui.is_rect_visible(r) {
            let TabLook { fill, outline } = if is_shown {
                look.active
            } else if hot {
                look.hovered
            } else {
                look.inactive
            };
            let outline = if resp.has_focus() {
                look.focus_outline
            } else {
                outline
            };
            let p = ui.painter();
            p.rect(
                r,
                tokens::RADIUS,
                fill,
                Stroke::new(1.0, outline),
                StrokeKind::Inside,
            );
            let at = pos2(r.left() + TITLE_PAD, r.center().y - t.galley.size().y / 2.0);
            p.galley(at, t.galley.clone(), color);
            if t.shared {
                let c = pos2(at.x + t.galley.size().x + LINK_W / 2.0, r.center().y);
                let link = Rect::from_center_size(c, vec2(12.0, 12.0));
                crate::icons::paint(p, link, Icon::Link, ui.visuals().weak_text_color());
            }
            let x = Rect::from_center_size(close_rect.center(), vec2(16.0, 16.0));
            if close.hovered() {
                p.rect_filled(x, tokens::RADIUS, ui.visuals().widgets.hovered.weak_bg_fill);
            }
            if close.has_focus() {
                p.rect_stroke(
                    x,
                    tokens::RADIUS,
                    Stroke::new(1.0, look.focus_outline),
                    StrokeKind::Inside,
                );
            }
            crate::icons::paint(p, x, Icon::Close, color);
            #[cfg(feature = "collab")]
            {
                if view == Some(SidebarView::Collab) {
                    crate::collab::badge(p, r, state.collab.unread());
                }
                if let Some(i) = note {
                    let dots = crate::collab::peer_colors(state, &state.tabs.tabs[i].path);
                    if !dots.is_empty() {
                        crate::collab::paint_dots(p, pos2(r.right() - 4.0, r.top() + 5.0), &dots);
                    }
                }
            }
        }
        resp.widget_info(|| {
            let mut label = match view {
                Some(_) => fill(tr("{view} panel"), &[("view", &t.name)]),
                None if t.stuck => fill(tr("{title}, not saved any more"), &[("title", &t.name)]),
                None if t.unsaved => format!("{} (unsaved)", t.name),
                None => t.name.clone(),
            };
            if t.shared {
                label = fill(tr("{title}, shared live"), &[("title", &label)]);
            }
            WidgetInfo::selected(Role::Tab, true, is_shown, label)
        });
        close.widget_info(|| {
            let label = fill(tr("Close {title}"), &[("title", &t.name)]);
            WidgetInfo::labeled(Role::Button, true, label)
        });
        if note.is_some() {
            crate::theme::record_row_with(ui.ctx(), "tabs", || t.name.clone(), color);
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            self.start_drag(ui.ctx(), vec![t.tab], shown_name_of(state, t.tab));
        }
        if close.clicked() || resp.middle_clicked() {
            self.closing.push(t.tab);
        } else if resp.clicked() {
            self.clicked = Some(t.tab);
        }
        if let Some(i) = note {
            tab_tip(&resp, state, i);
        }
        self.tab_context_menu(&resp, state, (area, group), t.tab, note);
    }

    fn tab_context_menu(
        &mut self,
        resp: &egui::Response,
        state: &mut AppState,
        (area, group): (Area, &Group),
        tab: TabId,
        note: Option<usize>,
    ) {
        let mut out = Vec::new();
        let alone = group.tabs().len() == 1;
        let alone_in_area = alone && self.layout.groups_in(area).len() == 1;
        crate::anim::context_menu(resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            match note {
                Some(i) => {
                    let closing = &mut self.closing;
                    crate::tab_ui::tab_menu(ui, state, i, group.tabs(), closing, &mut out);
                }
                None => {
                    if ui.button(tr("Close")).clicked() {
                        self.closing.push(tab);
                        ui.close();
                    }
                }
            }
            ui.separator();
            if let Some(op) = place_menu(ui, area, tab, alone, alone_in_area) {
                self.asks.push((tab, op));
            }
            if let Some(i) = note {
                crate::tab_ui::tab_file_menu(ui, state, i, &mut out);
            }
        });
        state.commands.extend(out);
    }

    fn tab_keys(&mut self, ui: &Ui, state: &mut AppState, group: &Group, at: usize) {
        let id = tab_button_id(group.tabs()[at]);
        let filter = EventFilter {
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        let last = group.tabs().len() - 1;
        let key = |k| ui.input(|i| i.modifiers.is_none() && i.key_pressed(k));
        let to = if key(Key::ArrowRight) {
            (at + 1) % (last + 1)
        } else if key(Key::ArrowLeft) {
            at.checked_sub(1).unwrap_or(last)
        } else if key(Key::Home) {
            0
        } else if key(Key::End) {
            last
        } else {
            at
        };
        if to != at {
            ui.memory_mut(|m| m.request_focus(tab_button_id(group.tabs()[to])));
        } else if key(Key::Delete) {
            self.closing.push(group.tabs()[at]);
            if let Some(next) = group.tabs().get(at + 1).or(group.tabs()[..at].last()) {
                ui.memory_mut(|m| m.request_focus(tab_button_id(*next)));
                state.ui.editor.keys_on_tab = Some(*next);
            }
        }
    }

    fn free_space(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        group: &Group,
        rect: Rect,
        out: &mut Vec<Command>,
    ) {
        let id = Id::NULL.with(("dock_free", group.id));
        let r = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
        if r.double_clicked() {
            out.push(Command::NewTab);
        }
        if r.drag_started_by(egui::PointerButton::Primary)
            && let Some(first) = group.shown()
        {
            let name = shown_name_of(state, first);
            let title = match group.tabs().len() {
                0 | 1 => name,
                n => format!("{name} +{}", n - 1),
            };
            self.start_drag(ui.ctx(), group.tabs().to_vec(), title);
        }
    }

    fn window_zone(&mut self, ui: &Ui, area: Area, bar: Rect, right_w: f32, font: &FontId) {
        if area != Area::Main || self.drag.is_none() {
            return;
        }
        let v = ui.visuals();
        let text = ui.painter().layout_no_wrap(
            tr("New window").to_string(),
            font.clone(),
            egui::Color32::PLACEHOLDER,
        );
        let w = right_w.max(text.size().x + 2.0 * TITLE_PAD);
        let zone = bar.with_min_x(bar.right() - w - BAR_INSET).shrink(2.0);
        let hot = ui
            .ctx()
            .pointer_latest_pos()
            .is_some_and(|p| zone.contains(p));
        let (fill, color) = if hot {
            (v.selection.bg_fill, v.selection.stroke.color)
        } else {
            (v.extreme_bg_color, v.strong_text_color())
        };
        let p = ui.painter().with_clip_rect(bar);
        p.rect(zone, 4.0, fill, v.selection.stroke, StrokeKind::Inside);
        p.galley(zone.center() - text.size() / 2.0, text, color);
        self.frames.zones.push(Zone {
            viewport: ViewportId::ROOT,
            rect: zone,
            place: Place::NewWindow,
            preview: zone,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn file_drop(
        &mut self,
        ui: &Ui,
        state: &mut AppState,
        group: GroupId,
        rects: &[Rect],
        strip: Rect,
        look: &Look,
        out: &mut Vec<Command>,
    ) {
        let ctx = ui.ctx();
        let pointer = ctx.pointer_latest_pos();
        let index = pointer.map_or(rects.len(), |p| crate::tab_ui::insert_slot(rects, p.x));
        if pointer.is_some_and(|p| strip.contains(p)) && state.ui.files.dragged_file(ctx) {
            state.ui.files.accept_drop(ctx);
            let x = super::drag::insert_x(rects, strip, index);
            ui.painter()
                .with_clip_rect(strip)
                .vline(x, strip.y_range().shrink(1.0), look.accent);
        }
        if let Some(path) = state.ui.files.take_drop(ctx, strip) {
            out.push(Command::OpenPath {
                path: path.clone(),
                new_tab: true,
                line: None,
            });
            self.file = Some((path, Place::Tab { group, index }));
        }
    }

    fn show_seam(&mut self, ui: &mut Ui, s: &Seam, look: &Look) {
        let id = Id::NULL.with(("dock_seam", s.split));
        let (across, icon) = if s.vertical {
            (vec2(0.0, SEAM_GRAB), CursorIcon::ResizeVertical)
        } else {
            (vec2(SEAM_GRAB, 0.0), CursorIcon::ResizeHorizontal)
        };
        let r = ui
            .interact(s.line.expand2(across), id, Sense::click_and_drag())
            .on_hover_and_drag_cursor(icon);
        let hot = r.hovered() || r.dragged() || r.has_focus();
        let (line, color) = if hot {
            (s.line.expand2(across / 4.0), look.separator_hot)
        } else {
            (s.line, look.separator)
        };
        ui.painter().rect_filled(line, 0.0, color);
        let (from, len, at) = if s.vertical {
            (s.whole.top(), s.whole.height(), s.line.top())
        } else {
            (s.whole.left(), s.whole.width(), s.line.left())
        };
        let share = (at - from) / len.max(1.0);
        r.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Splitter, true, tr("Resize the panes"));
            info.value = Some(f64::from(share));
            info
        });
        let mut to = None;
        if r.double_clicked() {
            to = Some(0.5);
        } else if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            to = Some((if s.vertical { p.y } else { p.x } - from) / len.max(1.0));
        } else if r.has_focus() {
            let (back, on) = if s.vertical {
                (Key::ArrowUp, Key::ArrowDown)
            } else {
                (Key::ArrowLeft, Key::ArrowRight)
            };
            let filter = EventFilter {
                horizontal_arrows: !s.vertical,
                vertical_arrows: s.vertical,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
            let step = ui.input(|i| f32::from(i.key_pressed(on)) - f32::from(i.key_pressed(back)));
            if step != 0.0 {
                to = Some(share + step * SEAM_STEP / len.max(1.0));
            }
        }
        if let Some(to) = to {
            let at = cut_at(s.whole, s.vertical, to);
            self.layout
                .set_fraction(s.split, at / (len - SEAM).max(1.0));
            ui.ctx().request_repaint();
        }
    }
}

fn tab_tip(resp: &egui::Response, state: &AppState, i: usize) {
    let t = &state.tabs.tabs[i];
    if t.is_empty() {
        return;
    }
    let stuck = |ui: &mut Ui| {
        if let Some(why) = state.docs.get(&t.path).and_then(crate::command::stuck_text) {
            ui.label(why);
        }
    };
    if state.tabs.is_untitled(&t.path) {
        resp.clone().on_hover_ui(|ui| {
            ui.label(tr("Not saved to a folder yet (Ctrl+S)"));
            stuck(ui);
        });
        return;
    }
    resp.clone().on_hover_ui(|ui| {
        crate::theme::tip_label(ui, t.path.display().to_string());
        stuck(ui);
        #[cfg(feature = "collab")]
        if let Some(tip) = crate::collab::tab_tip(state, &t.path) {
            ui.label(tip);
        }
    });
    if resp.hovered() && state.docs.get(&t.path).is_none() {
        let last = Id::NULL.with("tab_hover_prefetch");
        let same = resp
            .ctx
            .data(|d| d.get_temp::<std::path::PathBuf>(last))
            .is_some_and(|p| p == t.path);
        if !same {
            state.docs.prefetch.request(&t.path);
            resp.ctx.data_mut(|d| d.insert_temp(last, t.path.clone()));
        }
    }
}

pub(crate) fn place_menu(
    ui: &mut Ui,
    area: Area,
    tab: TabId,
    alone: bool,
    alone_in_area: bool,
) -> Option<DockOp> {
    let files = tab == SidebarView::Files.tab_id();
    let window = if files {
        tr("Another file tree in a new window")
    } else {
        tr("New window")
    };
    let main = if area.is_window() && !is_view(tab) {
        tr("Main window")
    } else {
        tr("Main area")
    };
    let mut picked = None;
    if (files || crate::sidebar::trees::is_tree(tab))
        && ui.button(tr("Open another file tree")).clicked()
    {
        picked = Some(DockOp::AnotherTree);
        ui.close();
    }
    if !alone {
        for (label, op) in [
            (tr("Split right"), DockOp::Split(Side::Right)),
            (tr("Split down"), DockOp::Split(Side::Bottom)),
        ] {
            if ui.button(label).clicked() {
                picked = Some(op);
                ui.close();
            }
        }
    }
    let items = [
        (true, main, DockOp::To(Area::Main), area != Area::Main),
        (
            true,
            tr("Sidebar"),
            DockOp::To(Area::Left),
            area != Area::Left,
        ),
        (
            true,
            tr("Right sidebar"),
            DockOp::To(Area::Right),
            area != Area::Right,
        ),
        (
            files || !(area.is_window() && alone_in_area),
            window,
            DockOp::NewWindow,
            true,
        ),
    ];
    ui.menu_button(tr("Move to"), |ui| {
        for (enabled, label, op, _) in items.into_iter().filter(|i| i.3) {
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                picked = Some(op);
                ui.close();
            }
        }
    });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pane_never_gets_smaller_than_its_minimum_unless_the_area_is() {
        let r = Rect::from_min_size(pos2(10.0, 0.0), vec2(401.0, 300.0));
        for (fraction, left) in [(0.0, 80.0), (0.5, 200.0), (1.0, 320.0)] {
            let (a, line, b) = cut(r, false, fraction);
            assert_eq!((a.width(), b.width()), (left, 400.0 - left));
            assert_eq!((a.right(), b.left()), (line.left(), line.right()));
        }
        let (a, _, b) = cut(
            Rect::from_min_size(pos2(0.0, 0.0), vec2(50.0, 61.0)),
            true,
            0.9,
        );
        assert_eq!((a.height(), b.height()), (30.0, 30.0));
        let (a, _, _) = cut(
            Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, 0.0)),
            true,
            0.9,
        );
        assert_eq!(a.height(), 0.0);
    }

    #[test]
    fn revealing_a_tab_scrolls_no_further_than_needed() {
        assert_eq!(scroll_into(0.0, (50.0, 80.0), 200.0), 0.0, "visible");
        assert_eq!(scroll_into(0.0, (300.0, 80.0), 200.0), 180.0, "its end");
        assert_eq!(scroll_into(250.0, (100.0, 80.0), 200.0), 100.0, "its start");
        assert_eq!(
            scroll_into(0.0, (100.0, 300.0), 200.0),
            100.0,
            "wider than the strip"
        );
    }
}
