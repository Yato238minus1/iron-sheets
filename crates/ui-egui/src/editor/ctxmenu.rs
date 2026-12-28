use super::{Link, apply, link_at, md_link_at};
use crate::command::Command;
use crate::keymap::shortcut_label;
use crate::state::AppState;
use iron_sheets_app_core::i18n::tr;
use iron_sheets_app_core::tr_noop;
use iron_sheets_core::FileKind;
use iron_sheets_md::edit::{self, EditOp};
use iron_sheets_md::table::{Align, Op as TableOp};
use std::ops::Range;

fn wiki_op(text: &str, sel: Range<usize>) -> EditOp {
    let inner = &text[sel.clone()];
    let at = if sel.is_empty() {
        sel.start + 2
    } else {
        sel.start + 4 + inner.len()
    };
    EditOp {
        range: sel,
        insert: format!("[[{inner}]]"),
        select: at..at,
    }
}

#[cfg(feature = "spell")]
fn spell_target(
    text: &str,
    at: usize,
    big: Option<&iron_sheets_md::WindowHighlighter>,
    join: bool,
) -> Option<(Range<usize>, String)> {
    let ls = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let le = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let skip = crate::editor::highlight::skip_ranges_at(text, big, ls, le)?;
    let r = iron_sheets_app_core::spell::candidate_at(&text[ls..le], &skip, at - ls, join)?;
    let word = r.start + ls..r.end + ls;
    Some((word.clone(), text[word].replace('\u{2019}', "'")))
}

#[cfg(feature = "spell")]
fn spell_target_id() -> egui::Id {
    egui::Id::NULL.with("ctxmenu_spell_target")
}

pub(crate) fn press_sel_id() -> egui::Id {
    egui::Id::NULL.with("ctxmenu_press_sel")
}

pub(crate) fn in_table_id() -> egui::Id {
    egui::Id::NULL.with("ctxmenu_in_table")
}

const TABLE_OPS: [&[(&str, TableOp)]; 4] = [
    &[
        (
            tr_noop!("Insert row above"),
            TableOp::InsertRow { below: false },
        ),
        (
            tr_noop!("Insert row below"),
            TableOp::InsertRow { below: true },
        ),
        (tr_noop!("Clear row"), TableOp::ClearRow),
        (tr_noop!("Delete row"), TableOp::DeleteRow),
    ],
    &[
        (
            tr_noop!("Insert column left"),
            TableOp::InsertCol { right: false },
        ),
        (
            tr_noop!("Insert column right"),
            TableOp::InsertCol { right: true },
        ),
        (tr_noop!("Clear column"), TableOp::ClearCol),
        (tr_noop!("Delete column"), TableOp::DeleteCol),
    ],
    &[
        (tr_noop!("Align left"), TableOp::Align(Align::Left)),
        (tr_noop!("Align center"), TableOp::Align(Align::Center)),
        (tr_noop!("Align right"), TableOp::Align(Align::Right)),
        (tr_noop!("No alignment"), TableOp::Align(Align::None)),
    ],
    &[(tr_noop!("Format table"), TableOp::Format)],
];

pub(crate) fn no_scroll_id() -> egui::Id {
    egui::Id::NULL.with("ctxmenu_no_scroll")
}

#[derive(Default)]
struct Picked {
    op: Option<EditOp>,
    table_op: Option<TableOp>,
    select_all: bool,
    paste: bool,
    paste_plain: bool,
    copy: bool,
    cut: bool,
    open: Option<bool>,
    app_link: bool,
    #[cfg(feature = "collab")]
    comment: bool,
    #[cfg(feature = "spell")]
    add_word: Option<(&'static str, String)>,
    #[cfg(feature = "plugins")]
    plugin_ctx: Option<(String, String, String, String)>,
}

fn item(ui: &mut egui::Ui, on: bool, label: &str, short: String) -> bool {
    let b = egui::Button::new(label);
    let b = if short.is_empty() {
        b
    } else {
        b.shortcut_text(short)
    };
    let r = ui.add_enabled(on, b).clicked();
    if r {
        ui.close();
    }
    r
}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut AppState,
    ti: usize,
    out: &super::EditorFrame,
    at: &mut usize,
) {
    if crate::anim::menu_key(&out.response) {
        on_menu_key(ui, state, ti, out, at);
    }
    if !out.response.secondary_clicked() && !out.response.context_menu_opened() {
        crate::anim::key_menu(&out.response);
        return;
    }
    let Some(tab) = state.tabs.tabs.get(ti) else {
        return;
    };
    let Some(doc) = state.docs.get(&tab.path) else {
        return;
    };
    let (kind, editable, path) = (doc.kind, !doc.read_only, tab.path.clone());
    if out.response.secondary_clicked()
        && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        && !on_right_click(ui, state, ti, out, p, at)
    {
        return;
    }
    let Some(tab) = state.tabs.tabs.get(ti) else {
        return;
    };
    let Some(doc) = state.docs.get(&path) else {
        return;
    };
    let len = doc.text.len();
    let sel = tab.cursor.clone().map_or(len..len, |r| {
        crate::editor::floor_boundary(&doc.text, r.start)
            ..crate::editor::floor_boundary(&doc.text, r.end)
    });
    *at = crate::editor::floor_boundary(&doc.text, *at);
    let markdown = kind == FileKind::Markdown;
    #[cfg(feature = "plugins")]
    let surface =
        crate::plugin_decos::editor_surface(crate::editor::live_mode(&state.config, tab, kind));
    let real =
        link_at(&doc.text, *at).or_else(|| markdown.then(|| md_link_at(&doc.text, *at)).flatten());
    let vlink = (real.is_none() && markdown)
        .then(|| {
            state
                .modules
                .get::<iron_sheets_app_core::vlinks::VLinks>(iron_sheets_app_core::modules::VLINKS)?
                .link_in(&path, &doc.text, *at)
        })
        .flatten();
    let link = real.or_else(|| {
        vlink.as_ref().map(|(_, t)| Link::Wiki {
            note: t.note.clone(),
            heading: t.heading.clone(),
        })
    });
    let mut convert = false;
    #[cfg(feature = "spell")]
    let spell = if markdown {
        let target = ui
            .data(|d| d.get_temp::<Option<(Range<usize>, String)>>(spell_target_id()))
            .flatten()
            .filter(|(r, _)| doc.text.get(r.clone()).is_some());
        target.and_then(|(r, word)| {
            state
                .modules
                .get::<iron_sheets_app_core::spell::SpellModule>(
                    iron_sheets_app_core::modules::SPELL,
                )
                .map(|m| (m.word_menu(&doc.text, r.clone()), word, r))
        })
    } else {
        None
    };
    let in_table = markdown
        && ui
            .data(|d| d.get_temp::<bool>(in_table_id()))
            .unwrap_or(false);
    let untitled = state.tabs.is_untitled(&path);
    #[cfg(feature = "collab")]
    let shared = crate::collab::session_of(state, &path).is_some();
    let mut p = Picked::default();
    crate::anim::context_menu(
        &out.response,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            #[cfg(feature = "spell")]
            if let Some(s) = spell
                .as_ref()
                .filter(|(m, ..)| *m != iron_sheets_app_core::spell::WordMenu::Fine)
            {
                spell_items(ui, editable, s, &mut p, false);
                ui.separator();
            }
            let has_sel = !sel.is_empty();
            p.cut = item(ui, editable && has_sel, tr("Cut"), "Ctrl+X".into());
            p.copy = item(ui, has_sel, tr("Copy"), "Ctrl+C".into());
            p.paste = item(ui, editable, tr("Paste"), "Ctrl+V".into());
            p.paste_plain = item(
                ui,
                editable,
                tr("Paste as plain text"),
                "Ctrl+Shift+V".into(),
            );
            p.select_all = item(ui, true, tr("Select all"), "Ctrl+A".into());
            p.app_link = !untitled && item(ui, true, tr("Copy iron-sheets link"), String::new());
            #[cfg(feature = "collab")]
            if shared {
                p.comment = item(ui, has_sel, tr("Comment"), String::new());
            }
            if markdown && editable {
                markdown_items(ui, &state.keymap, &doc.text, &sel, in_table, &mut p);
            }
            if link.is_some() {
                ui.separator();
                if item(ui, true, tr("Open link"), String::new()) {
                    p.open = Some(false);
                }
                if item(ui, true, tr("Open in new tab"), String::new()) {
                    p.open = Some(true);
                }
                convert = vlink.is_some()
                    && item(
                        ui,
                        editable,
                        iron_sheets_app_core::i18n::tr("Convert to real link"),
                        String::new(),
                    );
            }
            #[cfg(feature = "plugins")]
            if let Some(host) = state
                .modules
                .get::<iron_sheets_app_core::plugins::PluginHost>(
                    iron_sheets_app_core::modules::PLUGINS,
                )
            {
                let items: Vec<_> = host
                    .context_menu_items()
                    .into_iter()
                    .filter(|(_, c)| c.shown_on(surface) && (!c.when_selection || has_sel))
                    .collect();
                if !items.is_empty() {
                    ui.separator();
                    for (plugin, it) in items {
                        if item(ui, true, &it.label, String::new()) {
                            p.plugin_ctx = Some((
                                plugin.to_string(),
                                it.id.clone(),
                                it.cmd.clone(),
                                it.arg.clone(),
                            ));
                        }
                    }
                }
            }
        },
    );
    #[cfg(feature = "plugins")]
    if let Some((plugin, item_id, cmd, arg)) = p.plugin_ctx.take() {
        if let Some(host) = state
            .modules
            .get::<iron_sheets_app_core::plugins::PluginHost>(
                iron_sheets_app_core::modules::PLUGINS,
            )
        {
            let sel_text = (!sel.is_empty())
                .then(|| doc.text.get(sel.clone()).unwrap_or_default().to_string());
            host.send_context_menu(
                &plugin,
                &item_id,
                Some(path.clone()),
                Some([sel.start, sel.end]),
                sel_text,
                surface,
            );
        }
        if !cmd.is_empty() {
            state.commands.push(Command::Plugin {
                id: std::sync::Arc::from(format!("{plugin}/{cmd}")),
                arg,
            });
        }
    }
    if let Some((range, t)) = vlink.filter(|_| convert) {
        let edit = iron_sheets_app_core::vlinks::convert_edit(&path, &doc.text, range, &t);
        state.commands.push(edit);
    }
    if p.cut || p.copy {
        ui.ctx()
            .copy_text(doc.text.get(sel.clone()).unwrap_or_default().to_owned());
    }
    if p.cut {
        p.op = Some(EditOp {
            range: sel.clone(),
            insert: String::new(),
            select: sel.start..sel.start,
        });
    }
    #[cfg(feature = "spell")]
    if let Some((id, arg)) = p.add_word.take() {
        state.commands.push(Command::Module {
            id,
            path: std::path::PathBuf::new(),
            arg,
        });
    }
    let acted = p.cut
        || p.copy
        || p.paste
        || p.paste_plain
        || p.select_all
        || p.op.is_some()
        || p.table_op.is_some();
    #[cfg(feature = "collab")]
    if p.comment {
        state.commands.push(Command::Collab(
            iron_sheets_app_core::collab::session::Op::StartComment,
        ));
    }
    if p.app_link {
        state.commands.push(Command::CopyAppLink {
            path: path.clone(),
            at_caret: true,
        });
    }
    if let Some(o) = p.table_op {
        state.commands.push(Command::Table(o));
    }
    if let Some(op) = p.op {
        apply(state, ti, op);
    }
    if p.select_all {
        state.tabs.tabs[ti].pending_cursor = Some(0..len);
    }
    if p.paste {
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }
    if p.paste_plain {
        crate::editor::request_plain_paste(ui.ctx());
    }
    if let (Some(new_tab), Some(link)) = (p.open, link) {
        state.commands.push(match link {
            Link::Url(u) => Command::OpenUrl(u),
            Link::Wiki { note, heading } => {
                let note = if note.is_empty() {
                    path.file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    note
                };
                Command::OpenLink {
                    note,
                    heading,
                    from: Some(path),
                    new_tab,
                }
            }
        });
    }
    if acted {
        ui.memory_mut(|m| m.request_focus(super::editor_id(&state.tabs.tabs[ti])));
    }
}

fn on_right_click(
    ui: &egui::Ui,
    state: &mut AppState,
    ti: usize,
    out: &super::EditorFrame,
    p: egui::Pos2,
    at: &mut usize,
) -> bool {
    let Some(doc) = state
        .tabs
        .tabs
        .get(ti)
        .and_then(|t| state.docs.get(&t.path))
    else {
        return false;
    };
    let Some(b) = out.at.byte_at(p, &doc.text) else {
        return false;
    };
    *at = b;
    let before = ui
        .data(|d| d.get_temp::<Option<Range<usize>>>(press_sel_id()))
        .flatten();
    let keep = before.filter(|r| !r.is_empty() && r.contains(at));
    state.tabs.tabs[ti].pending_cursor = Some(keep.unwrap_or(*at..*at));
    ui.data_mut(|d| d.insert_temp(no_scroll_id(), true));
    #[cfg(feature = "spell")]
    remember_word(ui, state, ti, b);
    true
}

fn on_menu_key(
    ui: &egui::Ui,
    state: &AppState,
    ti: usize,
    out: &super::EditorFrame,
    at: &mut usize,
) {
    let Some(tab) = state.tabs.tabs.get(ti) else {
        return;
    };
    let Some(doc) = state.docs.get(&tab.path) else {
        return;
    };
    *at = crate::editor::floor_boundary(&doc.text, tab.sel.primary().head);
    let live = state.ui.editor.cache.get(&tab.id);
    let table = live
        .filter(|e| e.ver.is_some_and(|v| v.1 == doc.version))
        .and_then(|e| e.live.as_ref())
        .is_some_and(|l| l.table_at(&doc.text, *at).is_some());
    ui.data_mut(|d| d.insert_temp(in_table_id(), table));
    #[cfg(feature = "spell")]
    remember_word(ui, state, ti, *at);
    let caret = out.at.caret_rect(*at, &doc.text);
    let pos = caret.map_or(out.response.rect.left_top(), |r| r.left_bottom());
    let clip = ui.clip_rect();
    crate::anim::open_by_key(&out.response, pos.min(clip.max).max(clip.min));
}

#[cfg(feature = "spell")]
fn remember_word(ui: &egui::Ui, state: &AppState, ti: usize, at: usize) {
    let tab = &state.tabs.tabs[ti];
    let Some(doc) = state.docs.get(&tab.path) else {
        return;
    };
    let big = state.ui.editor.cache.get(&tab.id);
    let big = big.and_then(|e| e.big.as_ref());
    let target = state
        .modules
        .enabled(iron_sheets_app_core::modules::SPELL)
        .then(|| {
            state
                .modules
                .get::<iron_sheets_app_core::spell::SpellModule>(
                    iron_sheets_app_core::modules::SPELL,
                )
                .and_then(|m| spell_target(&doc.text, at, big, m.joins_formatted()))
        })
        .flatten();
    ui.data_mut(|d| d.insert_temp(spell_target_id(), target));
}

#[cfg(feature = "spell")]
#[derive(Default)]
pub struct SpellFix {
    pub requested: bool,
    open: Option<SpellOpen>,
}

#[cfg(feature = "spell")]
struct SpellOpen {
    tab: u64,
    range: Range<usize>,
    word: String,
    version: u64,
    caret: usize,
    focused: bool,
}

#[cfg(feature = "spell")]
fn spell_fix_target(
    text: &str,
    caret: usize,
    big: Option<&iron_sheets_md::WindowHighlighter>,
    m: &iron_sheets_app_core::spell::SpellModule,
) -> Option<(Range<usize>, String)> {
    use iron_sheets_app_core::spell::{WordMenu, candidates_with};
    let mut ls = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let mut le = text[caret..].find('\n').map_or(text.len(), |i| caret + i);
    for _ in 0..SPELL_FIX_LINES {
        if let Some(skip) = crate::editor::highlight::skip_ranges_at(text, big, ls, le) {
            let hit = candidates_with(&text[ls..le], &skip, m.joins_formatted())
                .into_iter()
                .rev()
                .map(|r| r.start + ls..r.end + ls)
                .filter(|r| r.start <= caret)
                .find(|r| m.word_menu(text, r.clone()) != WordMenu::Fine);
            if let Some(r) = hit {
                let word = text[r.clone()].replace('\u{2019}', "'");
                return Some((r, word));
            }
        }
        if ls == 0 {
            break;
        }
        le = ls - 1;
        ls = text[..le].rfind('\n').map_or(0, |i| i + 1);
    }
    None
}

#[cfg(feature = "spell")]
const SPELL_FIX_LINES: usize = 50;

#[cfg(feature = "spell")]
pub fn spell_fix(
    ui: &mut egui::Ui,
    state: &mut AppState,
    ti: usize,
    out: &super::EditorFrame,
    fix: &mut SpellFix,
) {
    use iron_sheets_app_core::modules::SPELL;
    use iron_sheets_app_core::spell::SpellModule;
    if (!fix.requested && fix.open.is_none()) || state.tabs.active != Some(ti) {
        return;
    }
    let Some(tab) = state.tabs.tabs.get(ti) else {
        return;
    };
    let Some(doc) = state.docs.get(&tab.path) else {
        return;
    };
    let Some(m) = state.modules.get::<SpellModule>(SPELL) else {
        fix.requested = false;
        return;
    };
    if std::mem::take(&mut fix.requested) {
        let caret = crate::editor::floor_boundary(&doc.text, tab.sel.primary().head);
        let big = state
            .ui
            .editor
            .cache
            .get(&tab.id)
            .and_then(|e| e.big.as_ref());
        fix.open = spell_fix_target(&doc.text, caret, big, m).map(|(range, word)| SpellOpen {
            tab: tab.id,
            range,
            word,
            version: doc.version,
            caret,
            focused: false,
        });
        if fix.open.is_none() {
            state
                .status
                .info(tr("No misspelled word at or before the caret"));
            return;
        }
    }
    let Some(o) = fix.open.as_mut() else {
        return;
    };
    let caret = crate::editor::floor_boundary(&doc.text, tab.sel.primary().head);
    if o.tab != tab.id || o.version != doc.version || (!o.focused && o.caret != caret) {
        fix.open = None;
        return;
    }
    let menu = m.word_menu(&doc.text, o.range.clone());
    let anchor = out
        .cursor_rect
        .unwrap_or_else(|| egui::Rect::from_min_size(out.origin, egui::Vec2::ZERO));
    let focus_first = !o.focused
        && matches!(&menu, iron_sheets_app_core::spell::WordMenu::Bad(l) if !l.is_empty());
    o.focused |= focus_first;
    let target = (menu, o.word.clone(), o.range.clone());
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let mut open = true;
    let mut p = Picked::default();
    egui::Popup::new(
        egui::Id::NULL.with("spell_fix"),
        ui.ctx().clone(),
        anchor,
        ui.layer_id(),
    )
    .kind(egui::PopupKind::Menu)
    .layout(egui::Layout::top_down_justified(egui::Align::Min))
    .open_bool(&mut open)
    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
    .show(|ui| spell_items(ui, !doc.read_only, &target, &mut p, focus_first));
    let refocus = p.op.is_some() || p.add_word.is_some() || (!open && esc);
    if let Some((id, arg)) = p.add_word.take() {
        state.commands.push(Command::Module {
            id,
            path: std::path::PathBuf::new(),
            arg,
        });
    }
    if !open || p.op.is_some() {
        fix.open = None;
    }
    if let Some(op) = p.op {
        apply(state, ti, op);
    }
    if refocus {
        fix.open = None;
        ui.memory_mut(|m| m.request_focus(super::editor_id(&state.tabs.tabs[ti])));
    }
}

#[cfg(feature = "spell")]
fn spell_items(
    ui: &mut egui::Ui,
    editable: bool,
    (menu, word, range): &(iron_sheets_app_core::spell::WordMenu, String, Range<usize>),
    p: &mut Picked,
    focus_first: bool,
) {
    use iron_sheets_app_core::spell::WordMenu;
    match menu {
        WordMenu::Bad(list) => {
            for (i, s) in list.iter().enumerate() {
                let r = ui.add_enabled(editable, egui::Button::new(s));
                if i == 0 && focus_first {
                    r.request_focus();
                }
                if r.clicked() {
                    ui.close();
                    p.op = Some(EditOp {
                        range: range.clone(),
                        insert: s.clone(),
                        select: range.start + s.len()..range.start + s.len(),
                    });
                }
            }
            if list.is_empty() {
                ui.add_enabled(false, egui::Button::new(tr("No suggestions")));
            }
            if item(ui, true, tr("Add to dictionary"), String::new()) {
                p.add_word = Some(("spell.add", word.clone()));
            }
            let label = tr("Add to workspace dictionary");
            if item(ui, true, label, String::new()) {
                p.add_word = Some(("spell.add_workspace", word.clone()));
            }
        }
        _ => {
            ui.add_enabled(false, egui::Button::new(tr("Looking for suggestions...")));
        }
    }
}

fn markdown_items(
    ui: &mut egui::Ui,
    keymap: &crate::keymap::Keymap,
    text: &str,
    sel: &Range<usize>,
    in_table: bool,
    p: &mut Picked,
) {
    let hint = |id: &str| {
        keymap
            .editor_bindings(id)
            .first()
            .map(shortcut_label)
            .unwrap_or_default()
    };
    ui.separator();
    ui.menu_button(tr("Format"), |ui| {
        for (label, id, marker) in [
            (tr("Bold"), "editor.bold", "**"),
            (tr("Italic"), "editor.italic", "*"),
            (tr("Strikethrough"), "", "~~"),
            (tr("Code"), "editor.code", "`"),
            (tr("Math"), "", "$"),
            (tr("Highlight"), "", "=="),
        ] {
            if item(ui, true, label, hint(id)) {
                p.op = Some(edit::toggle_wrap(text, sel.clone(), marker));
            }
        }
    });
    if item(ui, true, tr("Insert link"), hint("editor.link")) {
        p.op = Some(edit::insert_link(text, sel.clone()));
    }
    if item(ui, true, tr("Insert wiki link"), String::new()) {
        p.op = Some(wiki_op(text, sel.clone()));
    }
    if in_table {
        ui.menu_button(tr("Table"), |ui| {
            for (g, group) in TABLE_OPS.iter().enumerate() {
                if g > 0 {
                    ui.separator();
                }
                for (label, o) in *group {
                    if item(ui, true, tr(label), String::new()) {
                        p.table_op = Some(*o);
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "spell")]
    #[test]
    fn a_spell_target_is_a_checked_word_of_its_line() {
        let text = "intro\n\n```\nfenced wurd\n```\n\nplain wurd and `code wurd`\n";
        let at = |w: &str| text.find(w).expect("word");
        let fenced = at("fenced wurd") + 8;
        let plain = at("plain wurd") + 7;
        let code = at("code wurd") + 6;
        assert_eq!(
            spell_target(text, fenced, None, true),
            None,
            "inside a fence"
        );
        assert_eq!(
            spell_target(text, plain, None, true),
            Some((plain - 1..plain + 3, "wurd".to_string()))
        );
        assert_eq!(
            spell_target(text, code, None, true),
            None,
            "inside a code span"
        );
    }

    #[cfg(feature = "spell")]
    #[test]
    fn a_spell_target_is_the_whole_joined_word_only_when_joining() {
        let text = "a **Cre**ate and Teamkoleg:innen b\n";
        let at = |w: &str, k: usize| text.find(w).expect("word") + k;
        let word = |at: usize, join: bool| spell_target(text, at, None, join).map(|(_, w)| w);
        for k in [0, 2, 3, 5, 8] {
            assert_eq!(
                word(at("Cre**ate", k), true).as_deref(),
                Some("Cre**ate"),
                "{k}"
            );
        }
        assert_eq!(word(at("Cre**ate", 1), false).as_deref(), Some("Cre"));
        assert_eq!(word(at("Cre**ate", 6), false).as_deref(), Some("ate"));
        for join in [true, false] {
            for k in [2, 9, 11, 14] {
                assert_eq!(
                    word(at("Teamkoleg:innen", k), join).as_deref(),
                    Some("Teamkoleg:innen"),
                    "{k} {join}"
                );
            }
        }
    }

    #[test]
    fn wiki_op_places_the_caret() {
        assert_eq!(wiki_op("ab", 1..1).select, 3..3);
        let op = wiki_op("a bc d", 2..4);
        assert_eq!((op.insert.as_str(), op.select), ("[[bc]]", 8..8));
    }
}
