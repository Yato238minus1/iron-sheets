use super::{Link, apply, link_at, md_link_at};
use crate::command::Command;
use crate::keymap::format_shortcut;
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
) -> Option<(Range<usize>, String)> {
    use iron_sheets_app_core::spell;
    let word = spell::word_at(text, at)?;
    let ls = text[..word.start].rfind('\n').map_or(0, |i| i + 1);
    let le = text[word.end..]
        .find('\n')
        .map_or(text.len(), |i| word.end + i);
    let skip = crate::editor::highlight::skip_ranges_at(text, big, ls, le)?;
    let rel = word.start - ls..word.end - ls;
    spell::candidates(&text[ls..le], &skip)
        .contains(&rel)
        .then(|| (word.clone(), text[word].replace('\u{2019}', "'")))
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
    add_word: Option<String>,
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
    if !out.response.secondary_clicked() && !out.response.context_menu_opened() {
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
                .map(|m| (m.word_menu(&word), word, r))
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
                spell_items(ui, editable, s, &mut p);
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
        },
    );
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
    if let Some(arg) = p.add_word.take() {
        state.commands.push(Command::Module {
            id: "spell.add",
            path: std::path::PathBuf::new(),
            arg,
        });
    }
    let acted =
        p.cut || p.copy || p.paste || p.paste_plain || p.select_all || p.op.is_some() || p.table_op.is_some();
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
    {
        let big = state
            .ui
            .editor
            .cache
            .get(&state.tabs.tabs[ti].id)
            .and_then(|e| e.big.as_ref());
        let target = state
            .modules
            .enabled(iron_sheets_app_core::modules::SPELL)
            .then(|| spell_target(&doc.text, *at, big))
            .flatten();
        ui.data_mut(|d| d.insert_temp(spell_target_id(), target));
    }
    true
}

#[cfg(feature = "spell")]
fn spell_items(
    ui: &mut egui::Ui,
    editable: bool,
    (menu, word, range): &(iron_sheets_app_core::spell::WordMenu, String, Range<usize>),
    p: &mut Picked,
) {
    use iron_sheets_app_core::spell::WordMenu;
    match menu {
        WordMenu::Bad(list) => {
            for s in list {
                if item(ui, editable, s, String::new()) {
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
                p.add_word = Some(word.clone());
            }
        }
        _ => {
            ui.add_enabled(false, egui::Button::new(tr("Looking for suggestions...")));
        }
    }
    ui.separator();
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
            .map(format_shortcut)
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
                for (label, o) in group.iter() {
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
        assert_eq!(spell_target(text, fenced, None), None, "inside a fence");
        assert_eq!(
            spell_target(text, plain, None),
            Some((plain - 1..plain + 3, "wurd".to_string()))
        );
        assert_eq!(spell_target(text, code, None), None, "inside a code span");
    }

    #[test]
    fn wiki_op_places_the_caret() {
        assert_eq!(wiki_op("ab", 1..1).select, 3..3);
        let op = wiki_op("a bc d", 2..4);
        assert_eq!((op.insert.as_str(), op.select), ("[[bc]]", 8..8));
    }
}
