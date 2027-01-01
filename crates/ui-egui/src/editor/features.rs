#[path = "ctxmenu.rs"]
pub(crate) mod ctxmenu;
#[cfg(feature = "d2")]
#[path = "d2_ide.rs"]
mod d2_ide;
#[path = "find.rs"]
mod find;
pub(crate) use find::PreviewFind;
#[path = "math_popup.rs"]
mod math_popup;
#[path = "paste_image.rs"]
pub(crate) mod paste_image;
#[cfg(feature = "typst")]
#[path = "../typst_ui/ide.rs"]
mod typst_ide;
#[path = "wiki.rs"]
mod wiki;

use super::gutter::DiffMark;
use crate::command::Command;
use crate::state::AppState;
use egui::{Id, Pos2, Rect, Response, Ui};
use iron_sheets_app_core::docs::Doc;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::modules::VLINKS;
use iron_sheets_app_core::vlinks::VLinks;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::PagePreview;
use iron_sheets_core::typst_paths;
use iron_sheets_md::edit::EditOp;
use std::ops::Range;
use std::path::PathBuf;

#[derive(Default)]
pub struct EditorFeatures {
    find: find::Find,
    wiki: wiki::Wiki,
    math: math_popup::MathPopup,
    #[cfg(feature = "typst")]
    typst: typst_ide::TypstIde,
    #[cfg(feature = "d2")]
    d2: d2_ide::D2Ide,
    pasting: paste_image::Pasting,
    paste_when_saved: Option<Paste>,
    menu_at: usize,
    #[cfg(feature = "spell")]
    pub spell_fix: ctxmenu::SpellFix,
    probe: Option<(std::path::PathBuf, u64, usize, Option<Link>, egui::Vec2)>,
}

struct Paste {
    tab: u64,
    img: std::sync::Arc<egui::ColorImage>,
    at: Range<usize>,
    version: u64,
}

pub trait Locate {
    fn byte_at(&self, pos: Pos2, text: &str) -> Option<usize>;
    fn spot(&self, pos: Pos2) -> Option<usize>;
    fn caret_rect(&self, byte: usize, text: &str) -> Option<Rect>;
    fn caret_rect_near(&self, pos: Pos2, text: &str) -> Option<Rect> {
        self.caret_rect(self.byte_at(pos, text)?, text)
    }
}

pub struct EditorFrame<'a> {
    pub at: &'a dyn Locate,
    pub origin: egui::Pos2,
    pub cursor_rect: Option<Rect>,
    pub response: Response,
    pub viewport: Rect,
    pub hunk_click: Option<DiffMark>,
    pub embeds: Vec<Rect>,
}

fn cursor_range(tab: &crate::tabs::Tab, doc: &iron_sheets_app_core::docs::Doc) -> Range<usize> {
    let len = doc.text.len();
    tab.cursor.clone().map_or(len..len, |r| {
        crate::editor::floor_boundary(&doc.text, r.start)
            ..crate::editor::floor_boundary(&doc.text, r.end)
    })
}

pub(crate) fn editor_id(tab: &crate::tabs::Tab) -> Id {
    Id::NULL.with(("editor", tab.id, tab.nav_gen))
}

fn finish_paste(state: &mut AppState, d: paste_image::Done) {
    let name = match d.res {
        Ok(n) => n,
        Err(e) => {
            return state.status.error(fill(
                tr("Could not save the pasted image: {error}"),
                &[("error", &e)],
            ));
        }
    };
    state.tree.invalidate(&d.dir);
    state.indexer.file_changed(d.dir.join(&name));
    state
        .ui
        .md_preview
        .images_mut()
        .note_created(d.dir.join(&name));
    let mut insert = if FileKind::from_path(&d.note) == FileKind::Typst {
        typst_paths::reference(&d.dir.join(&name), &d.note, &state.workspace.roots)
    } else {
        format!("![[{name}]]")
    };
    let Some(doc) = state.docs.get_mut(&d.note).filter(|doc| !doc.read_only) else {
        return state.status.error(fill(
            tr("Saved {name}, but its note is gone or read-only: link not inserted"),
            &[("name", &name)],
        ));
    };
    let range = if doc.version == d.version {
        d.caret
    } else {
        let mut at = d.caret.start.min(doc.text.len());
        if !doc.text.is_char_boundary(at) {
            at += doc.text.as_bytes()[at..]
                .iter()
                .position(|&b| b == b'\n')
                .unwrap_or(doc.text.len() - at);
        }
        at..at
    };
    if doc.kind == FileKind::Typst {
        insert = typst_paths::placed(&doc.text, range.clone(), &insert, 1);
    }
    let end = range.start + insert.len();
    if doc.apply_edit(range, &insert) {
        if let Some(t) = state.tabs.tabs.iter_mut().find(|t| t.path == d.note) {
            t.pending_cursor = Some(end..end);
        }
    } else {
        state.status.error(fill(
            tr("Saved {name}, but the link could not be inserted"),
            &[("name", &name)],
        ));
    }
}

fn complete_pressed(ui: &Ui, state: &AppState) -> bool {
    ui.input_mut(|i| {
        let hit = crate::keys_egui::editor_pressed(&state.keymap, i, "editor.complete");
        if hit && (i.modifiers.ctrl || i.modifiers.command) {
            i.events
                .retain(|e| !matches!(e, egui::Event::Text(t) if t == " " || t == "\0"));
        }
        hit
    })
}

fn apply(state: &mut AppState, ti: usize, op: EditOp) -> Option<u64> {
    let path = state.tabs.tabs.get(ti).map(|t| t.path.clone())?;
    let doc = state.docs.get_mut(&path).filter(|d| !d.read_only)?;
    if doc.apply_edit(op.range.clone(), &op.insert) {
        let ver = doc.version;
        state.tabs.tabs[ti].pending_cursor = Some(op.select);
        Some(ver)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Wiki {
        note: String,
        heading: Option<String>,
    },
    Url(String),
    Line(u32),
}

fn line_at(text: &str, at: usize) -> Option<(&str, usize)> {
    let at = at.min(text.len());
    if !text.is_char_boundary(at) {
        return None;
    }
    let ls = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let le = text[at..].find('\n').map_or(text.len(), |i| at + i);
    Some((&text[ls..le], at - ls))
}

pub fn link_at(text: &str, at: usize) -> Option<Link> {
    let (line, col) = line_at(text, at)?;
    let b = line.as_bytes();
    let open = (0..=(col + 1).min(b.len().saturating_sub(2)))
        .rev()
        .find(|&i| b[i..].starts_with(b"[[") && (i <= col || b[col] == b'!'));
    if let Some(open) = open {
        if let Some(close) = line[open + 2..].find("]]") {
            let end = open + 2 + close;
            if col <= end + 2 {
                let t = iron_sheets_core::links::parse_wikilink(&line[open + 2..end]);
                return Some(Link::Wiki {
                    note: t.note.to_string(),
                    heading: t
                        .heading
                        .map(str::to_string)
                        .or_else(|| t.block.map(|b| format!("^{b}"))),
                });
            }
        }
    }
    let stop = |c: char| {
        c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>' | '[' | ']' | '"' | '\'' | '`')
    };
    let s = line[..col].rfind(stop).map_or(0, |i| {
        i + line[i..].chars().next().map_or(1, char::len_utf8)
    });
    let e = line[col..].find(stop).map_or(line.len(), |i| col + i);
    if s >= e {
        return None;
    }
    let tok = line[s..e].trim_end_matches(['.', ',', ';', ':', '!', '?']);
    let l = tok.to_ascii_lowercase();
    if l.starts_with("http://")
        || l.starts_with("https://")
        || l.starts_with("mailto:")
        || iron_sheets_core::applink::is_app_link(&l)
    {
        return Some(Link::Url(tok.to_string()));
    }
    None
}

pub fn md_link_at(text: &str, at: usize) -> Option<Link> {
    if let Some(line) = iron_sheets_md::model::footnote_jump(text, at) {
        return Some(Link::Line(line));
    }
    let (line, col) = line_at(text, at)?;
    let Some(label) = label_at(line, col) else {
        return dest_at(line, col).or_else(|| reference(text, &line[shortcut_at(line, col)?]));
    };
    let after = label.end + 1;
    if line[after..].starts_with('(') {
        let dest = after + 1 + usize::from(line[after + 1..].starts_with('<'));
        return dest_at(line, dest).or_else(|| link_at(line, dest));
    }
    let name = line[after..]
        .strip_prefix('[')
        .and_then(|r| r.split_once(']'))
        .map(|(name, _)| name)
        .filter(|name| !name.is_empty())
        .unwrap_or(&line[label]);
    reference(text, name)
}

fn shortcut_at(line: &str, col: usize) -> Option<Range<usize>> {
    let b = line.as_bytes();
    let bracket =
        |i: &usize| matches!(b[*i], b'[' | b']') && !iron_sheets_md::math::escaped(b, 0, *i);
    let from = col + usize::from(b.get(col) == Some(&b'['));
    let open = (0..from).rev().find(bracket).filter(|&i| b[i] == b'[')?;
    let close = (open + 1..b.len())
        .find(bracket)
        .filter(|&i| b[i] == b']' && i >= col)?;
    let around = (open.checked_sub(1).map(|i| b[i]), b.get(close + 1));
    let link = !matches!(
        around,
        (Some(b'[' | b']'), _) | (_, Some(b'[' | b']' | b'(' | b':'))
    );
    link.then_some(open + 1..close)
}

fn reference(text: &str, name: &str) -> Option<Link> {
    let key = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let name = key(name);
    text.match_indices("]:").find_map(|(i, _)| {
        let start = text[..i].rfind('\n').map_or(0, |n| n + 1);
        let defined = text[start..i].trim_start().strip_prefix('[')?;
        if defined.starts_with('^') || key(defined) != name {
            return None;
        }
        let dest = text[i + 2..].split('\n').next()?.trim();
        let dest = match dest.strip_prefix('<') {
            Some(d) => d.split('>').next()?,
            None => dest.split([' ', '\t']).next()?,
        };
        let inline = format!("[](<{dest}>)");
        dest_at(&inline, 4).or_else(|| link_at(&inline, 4))
    })
}

fn label_at(line: &str, col: usize) -> Option<Range<usize>> {
    let b = line.as_bytes();
    let plain = |i: usize| !iron_sheets_md::math::escaped(b, 0, i);
    let from = col + usize::from(b.get(col) == Some(&b'['));
    let mut open = Vec::new();
    for i in (0..b.len()).filter(|&i| matches!(b[i], b'[' | b']') && plain(i)) {
        if b[i] == b'[' {
            open.push(i);
        } else if let Some(o) = open.pop()
            && o < from
            && i >= col
            && matches!(b.get(i + 1), Some(b'(' | b'['))
        {
            return Some(o + 1..i);
        }
    }
    None
}

fn dest_at(line: &str, col: usize) -> Option<Link> {
    let lead = line.len() - line.trim_start().len();
    let (line, col) = (&line[lead..], col.checked_sub(lead)?);
    let scan = iron_sheets_core::links::scan_markdown_spans(line);
    let (sp, l) = scan
        .spans
        .iter()
        .zip(scan.links)
        .find(|(s, _)| !s.wiki && s.start <= col && col <= s.end)?;
    let rest = &line[sp.end..];
    let e = if sp.angle {
        rest.find('>')
    } else {
        rest.find([')', ' ', '\t'])
    };
    let heading = rest[..e.unwrap_or(rest.len())]
        .split_once('#')
        .map(|(_, f)| crate::preview::markdown::layout::percent_decode(f))
        .filter(|h| !h.is_empty());
    Some(Link::Wiki {
        note: l.target,
        heading,
    })
}

pub fn note_link_at(text: &str, at: usize) -> Option<String> {
    match link_at(text, at).or_else(|| md_link_at(text, at)) {
        Some(Link::Wiki { note, .. }) => Some(note).filter(|n| !n.is_empty()),
        _ => None,
    }
}

fn any_link_at(state: &AppState, doc: &Doc, byte: usize) -> Option<Link> {
    link_at(&doc.text, byte).or_else(|| {
        if doc.kind != FileKind::Markdown {
            return None;
        }
        if let Some(l) = md_link_at(&doc.text, byte) {
            return Some(l);
        }
        let v = state.modules.get::<VLinks>(VLINKS)?;
        let (_, t) = v.link_in(&doc.path, &doc.text, byte)?;
        Some(Link::Wiki {
            note: t.note,
            heading: t.heading,
        })
    })
}

fn follow(link: Link, path: PathBuf, new_tab: bool) -> Command {
    match link {
        Link::Url(u) => Command::OpenUrl(u),
        Link::Line(line) => Command::OpenPath {
            path,
            new_tab: false,
            line: Some(line),
        },
        Link::Wiki { note, heading } => Command::OpenLink {
            note,
            heading,
            from: Some(path),
            new_tab,
        },
    }
}

impl EditorFeatures {
    #[cfg(feature = "d2")]
    pub fn d2_problems(&self, version: u64) -> &[iron_sheets_app_core::d2::Problem] {
        self.d2.problems(version)
    }

    pub(crate) fn find_model(&self) -> &crate::editor::find_model::FindModel {
        &self.find.model
    }

    pub(crate) fn preview_find(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        ti: usize,
    ) -> Option<PreviewFind> {
        let tab = state.tabs.tabs.get(ti)?;
        let (tab_id, path) = (tab.id, tab.path.clone());
        let preview_only = tab.view == iron_sheets_core::config::ViewMode::Preview;
        let offset = tab.preview_scroll.offset;
        if preview_only && state.find_request && state.tabs.active == Some(ti) {
            state.find_request = false;
            self.find.open_for(tab_id, None, 0, state.config.find_regex);
        }
        if !self.find.shown_for(tab_id) {
            return None;
        }
        if preview_only && let Some(doc) = state.ui.md_preview.parsed_arc(&path) {
            let from = state
                .ui
                .md_preview
                .tops_of(&path)
                .map_or(0, |t| t.partition_point(|y| *y < offset));
            self.find.preview_bar(ui, state, ti, (doc.0, &doc.1), from);
        }
        self.find.preview_paint(
            preview_only,
            state.docs.get(&path).map(|d| d.version),
            state.config.animations_on(state.system_animations) && state.config.anim_search_hit,
        )
    }

    fn math_after(&mut self, ui: &mut Ui, state: &mut AppState, ti: usize, caret: Option<Rect>) {
        let Some(tab) = state.tabs.tabs.get(ti) else {
            return;
        };
        let id = editor_id(tab);
        self.math.dismiss_if_clicked_outside(ui);
        let ok = state.config.math_autocomplete
            && state.config.math_in_markdown
            && !self.wiki.active()
            && ui.memory(|m| m.has_focus(id));
        match state.docs.get(&tab.path) {
            Some(doc) if ok && doc.kind == FileKind::Markdown && !doc.read_only => {
                let sel = cursor_range(tab, doc);
                self.math
                    .sync(doc, &sel, &tab.path, state.config.math_syntax, false);
            }
            _ => {
                self.math.close();
                return;
            }
        }
        if let Some(caret) = caret
            && let Some(op) = self.math.popup(ui, caret)
        {
            self.math_apply(state, ti, op);
            ui.memory_mut(|m| m.request_focus(id));
        }
        if self.math.model.active() || self.math.model.in_session() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        tab: true,
                        escape: true,
                    },
                );
            });
        }
    }

    pub fn consume_wiki_nav(&mut self, ctx: &egui::Context) {
        self.wiki.consume_nav_keys(ctx);
    }

    pub fn wiki_selected(&self) -> Option<usize> {
        self.wiki.active().then(|| self.wiki.model.selected())
    }

    pub fn wiki_warm(&self, indexer: &iron_sheets_core::index::Indexer) -> bool {
        self.wiki.model.is_warm(indexer)
    }

    pub fn find_hits(
        &self,
        tab_id: u64,
    ) -> Option<(&[iron_sheets_app_core::editor::find_model::Match], usize)> {
        self.find
            .shown_for(tab_id)
            .then(|| (self.find.model.matches(), self.find.model.current_index()))
    }

    pub fn before(&mut self, ui: &mut Ui, state: &mut AppState, ti: usize) {
        while let Ok(d) = self.pasting.rx.try_recv() {
            finish_paste(state, d);
        }
        let Some(tab) = state.tabs.tabs.get(ti) else {
            return;
        };
        let tab_id = tab.id;
        let id = editor_id(tab);
        let Some(doc) = state.docs.get(&tab.path) else {
            return;
        };
        let untitled = state.docs.is_untitled(&tab.path);
        if let Some(p) = self
            .paste_when_saved
            .take_if(|p| p.tab == tab_id && (p.version != doc.version || !untitled))
        {
            if p.version == doc.version {
                let path = tab.path.clone();
                return self.paste(ui.ctx(), state, path, p);
            }
            let text = tr("The note has changed: paste the picture again after saving");
            state.status.info(text);
        }
        let on_link = |pos: Pos2| {
            state
                .ui
                .editor
                .byte_at(tab_id, doc.version, pos)
                .is_some_and(|b| link_at(&doc.text, b).is_some())
        };
        ui.input_mut(|i| {
            i.events.retain(
                |e| !matches!(e, egui::Event::MiddleClickPaste { pos, .. } if on_link(*pos)),
            );
        });
        let followed = ui.memory(|m| m.has_focus(id)).then(|| {
            ui.input_mut(|i| {
                let shift = i.modifiers.shift;
                let held = i
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { repeat: true, .. }));
                (crate::keys_egui::editor_pressed(&state.keymap, i, "editor.follow_link") && !held)
                    .then_some(shift)
            })
        });
        if let Some(new_tab) = followed.flatten()
            && !matches!(doc.kind, FileKind::Other | FileKind::Svg | FileKind::Html)
            && let Some(link) = any_link_at(state, doc, tab.sel.primary().head)
        {
            let cmd = follow(link, tab.path.clone(), new_tab);
            state.commands.push(cmd);
            return;
        }
        if doc.read_only {
            self.wiki.close();
            self.math.close();
            return;
        }
        if doc.kind == FileKind::Markdown && ui.ctx().cumulative_frame_nr() > 0 {
            let hint = ui.memory(|m| m.has_focus(id))
                && ui.input(|i| {
                    i.events.iter().any(
                        |e| matches!(e, egui::Event::Text(t) if t.contains('[') || t.contains('#')),
                    )
                });
            self.wiki.prefetch(state, hint);
        }
        if state.find_request && state.tabs.active == Some(ti) {
            state.find_request = false;
            let sel = tab
                .cursor
                .clone()
                .and_then(|r| Some((r.clone(), doc.text.get(r)?)));
            let regex = state.config.find_regex;
            if std::mem::take(&mut state.find_replace) {
                self.find.open_replace(tab_id, sel, doc.version, regex);
            } else {
                self.find.open_for(tab_id, sel, doc.version, regex);
            }
        }
        if ui.input_mut(|i| crate::keys_egui::editor_pressed(&state.keymap, i, "editor.replace")) {
            let sel = tab
                .cursor
                .clone()
                .and_then(|r| Some((r.clone(), doc.text.get(r)?)));
            self.find
                .open_replace(tab_id, sel, doc.version, state.config.find_regex);
        }
        if self.find.shown_for(tab_id) {
            self.find.bar(ui, state, ti, id);
        }
        if !ui.memory(|m| m.has_focus(id)) {
            self.wiki.close();
            self.math.close();
            return;
        }
        let Some(tab) = state.tabs.tabs.get(ti) else {
            return;
        };
        let Some(doc) = state.docs.get(&tab.path) else {
            return;
        };
        let sel = cursor_range(tab, doc);
        let path = tab.path.clone();
        let kind = doc.kind;
        let pasted = ui.input_mut(|i| {
            let n = i
                .events
                .iter()
                .position(|e| matches!(e, egui::Event::PasteImage(_)))?;
            match i.events.remove(n) {
                egui::Event::PasteImage(img) => Some(img),
                _ => None,
            }
        });
        if let Some(img) = pasted {
            let paste = Paste {
                tab: tab_id,
                img,
                at: sel,
                version: doc.version,
            };
            return self.paste(ui.ctx(), state, path, paste);
        }
        #[cfg(feature = "typst")]
        if kind == FileKind::Typst {
            let manual = complete_pressed(ui, state);
            if let Some(r) = self
                .typst
                .stop_key(ui, state.tabs.tabs[ti].sel.ranges().len())
                && let Some(t) = state.tabs.tabs.get_mut(ti)
            {
                t.pending_cursor = Some(r);
            }
            if let Some(op) = self.typst.keys(ui, state, ti, manual)
                && let Some(ver) = apply(state, ti, op)
            {
                self.typst.applied(ver);
            }
            self.wiki.close();
            self.math.close();
            return;
        }
        #[cfg(feature = "d2")]
        if self.d2.active() || d2_ide::D2Ide::wants(state, ti) {
            let manual = kind == FileKind::D2 && complete_pressed(ui, state);
            if let Some(op) = self.d2.keys(ui, state, ti, manual) {
                if let Some(ver) = apply(state, ti, op) {
                    self.d2.applied(ver);
                    self.wiki.note_doc(&path, ver);
                }
                return;
            }
        }
        if kind != FileKind::Markdown {
            self.wiki.close();
            self.math.close();
            return;
        }
        let manual = complete_pressed(ui, state);
        #[cfg(feature = "d2")]
        if manual && d2_ide::D2Ide::wants(state, ti) {
            self.d2.keys(ui, state, ti, true);
        }
        self.wiki.set_focused(id);
        self.wiki
            .sync_range(state, &doc.text, &sel, &path, doc.version, manual);
        let mut escaped = false;
        let accepted = self.wiki.keys(ui, &state.config, &mut escaped);
        if escaped {
            ui.memory_mut(|m| m.request_focus(id));
        }
        if let Some(op) = accepted
            && let Some(ver) = apply(state, ti, op)
        {
            self.wiki.note_doc(&path, ver);
        }
        self.math_keys(ui, state, ti, manual);
    }

    fn paste(&mut self, ctx: &egui::Context, state: &mut AppState, path: PathBuf, p: Paste) {
        let kind = FileKind::from_path(&path);
        if !matches!(kind, FileKind::Markdown | FileKind::Typst) {
            let text = tr("Images can be pasted into Markdown and Typst notes only");
            return state.status.info(text);
        }
        if state.docs.is_untitled(&path) {
            let save = Command::SaveAs {
                path,
                after: iron_sheets_app_core::dialogs::AfterSave::Nothing,
            };
            let text = tr("Save the note first to paste images");
            state.notify(text, Some((tr("Save as..."), save)), 12);
            if let Some(old) = self.paste_when_saved.replace(p)
                && state.tabs.tabs.iter().any(|t| t.id == old.tab)
            {
                let text = tr("Until the note is saved, only the last picture is kept");
                state.status.info(text);
            }
            return;
        }
        let (dir, warn) = paste_image::attachment_dir(&state.config, &path, &state.workspace.roots);
        if let Some(w) = warn {
            state.status.info(w);
        }
        let roots = &state.workspace.roots;
        let shown = if kind == FileKind::Typst {
            typst_paths::reaches(&dir, &path, roots)
        } else {
            roots.iter().any(|r| dir.starts_with(r))
        };
        if !shown {
            state.status.info(tr("The attachment folder is outside the workspace: the image link will not resolve in the preview"));
        }
        self.pasting.start(ctx, p.img, dir, path, p.at, p.version);
    }

    fn math_keys(&mut self, ui: &mut Ui, state: &mut AppState, ti: usize, manual: bool) {
        let math_on = state.config.math_autocomplete && state.config.math_in_markdown;
        let Some(tab) = state.tabs.tabs.get(ti) else {
            return;
        };
        let Some(doc) = state
            .docs
            .get(&tab.path)
            .filter(|_| math_on && !self.wiki.active())
        else {
            self.math.close();
            return;
        };
        iron_sheets_app_core::editor::math_complete::warm();
        let carets = tab.sel.ranges().len();
        if manual {
            let sel = cursor_range(tab, doc);
            self.math
                .sync(doc, &sel, &tab.path, state.config.math_syntax, true);
        }
        match self.math.keys(ui, &state.config, carets) {
            Some(math_popup::MathKey::Accept(op)) => self.math_apply(state, ti, op),
            Some(math_popup::MathKey::Jump(r)) => {
                if let Some(t) = state.tabs.tabs.get_mut(ti) {
                    t.pending_cursor = Some(r);
                }
            }
            Some(math_popup::MathKey::Escaped) => {
                let id = state.tabs.tabs.get(ti).map(editor_id);
                if let Some(id) = id {
                    ui.memory_mut(|m| m.request_focus(id));
                }
            }
            None => {}
        }
    }

    fn math_apply(&mut self, state: &mut AppState, ti: usize, op: EditOp) {
        let caret = op.select.start;
        if let Some(ver) = apply(state, ti, op) {
            let path = &state.tabs.tabs[ti].path;
            let len = state.docs.get(path).map_or(0, |d| d.text.len());
            self.math.applied(ver, len, caret);
            self.wiki.note_doc(path, ver);
        }
    }

    pub fn after(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        ti: usize,
        out: &EditorFrame,
        canvas: &super::view::Canvas<'_>,
        visible: Range<usize>,
    ) {
        if state
            .tabs
            .tabs
            .get(ti)
            .is_some_and(|t| self.find.shown_for(t.id) || self.find.refocus.is_some())
        {
            self.find
                .paint_units(ui, canvas, visible.clone(), out.viewport);
        }
        let on =
            state.config.animations_on(state.system_animations) && state.config.anim_search_hit;
        if let Some(tab) = state.tabs.tabs.get_mut(ti)
            && let Some(v) = state.docs.get(&tab.path).map(|d| d.version)
            && let Some(hit) = tab.live_hit(v)
        {
            let pulse = crate::anim::hit_pulse_now(ui.ctx(), hit, on);
            super::view::paint_range(
                &ui.painter_at(out.viewport),
                canvas,
                visible.clone(),
                hit.range.clone(),
                crate::anim::HIT_FILL,
                3.0 * pulse.clamp(0.0, 1.0),
            );
        }
        let Some(tab) = state.tabs.tabs.get(ti) else {
            return;
        };
        let id = editor_id(tab);
        let path = tab.path.clone();
        if let Some((line, left)) = super::flash_of(ui.ctx(), &path)
            && let Some(doc) = state.docs.get(&path)
        {
            let start = iron_sheets_app_core::command::nth_line_start(&doc.text, line);
            let end = doc.text[start..]
                .find('\n')
                .map_or(doc.text.len(), |i| start + i + 1);
            let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.6 * left);
            super::view::paint_range(
                &ui.painter_at(out.viewport),
                canvas,
                visible.start..visible.end,
                start..end,
                fill,
                0.0,
            );
        }
        let clicked_outside = self.wiki.dismiss_if_clicked_outside(ui);
        if !clicked_outside
            && ui.memory(|m| m.has_focus(id))
            && let Some(doc) = state.docs.get(&path)
            && doc.kind == FileKind::Markdown
            && !doc.read_only
        {
            let sel = cursor_range(tab, doc);
            self.wiki
                .sync_range(state, &doc.text, &sel, &path, doc.version, false);
        }
        if let (true, Some(caret)) = (
            self.wiki.active() || self.wiki.model.listing(),
            out.cursor_rect,
        ) {
            if let Some(op) = self.wiki.popup(ui, caret) {
                if let Some(ver) = apply(state, ti, op) {
                    self.wiki.note_doc(&path, ver);
                }
                ui.memory_mut(|m| m.request_focus(id));
            }
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        tab: true,
                        escape: true,
                    },
                );
            });
        }
        self.math_after(ui, state, ti, out.cursor_rect);
        #[cfg(feature = "typst")]
        {
            let focused = ui.memory(|m| m.has_focus(id));
            if let Some(op) = self.typst.after(ui, state, ti, out, focused)
                && let Some(ver) = apply(state, ti, op)
            {
                self.typst.applied(ver);
                ui.memory_mut(|m| m.request_focus(id));
            }
        }
        #[cfg(feature = "d2")]
        {
            let focused = ui.memory(|m| m.has_focus(id));
            let painter = ui.painter_at(out.viewport);
            let mut paint = |r: Range<usize>, c| {
                super::view::paint_range(&painter, canvas, visible.clone(), r, c, 0.0);
            };
            if let Some(op) = self.d2.after(ui, state, ti, out, &mut paint, focused)
                && let Some(ver) = apply(state, ti, op)
            {
                self.d2.applied(ver);
                self.wiki.note_doc(&path, ver);
                ui.memory_mut(|m| m.request_focus(id));
            }
        }
        ctxmenu::show(ui, state, ti, out, &mut self.menu_at);
        #[cfg(feature = "spell")]
        ctxmenu::spell_fix(ui, state, ti, out, &mut self.spell_fix);
        let Some(doc) = state.docs.get(&path) else {
            return;
        };
        if matches!(
            doc.kind,
            FileKind::Other | FileKind::Svg | FileKind::Html | FileKind::D2
        ) {
            return;
        }
        let (cmd, shift, clicked, middle, pos) = ui.input(|i| {
            (
                i.modifiers.command,
                i.modifiers.shift,
                i.pointer.primary_clicked(),
                i.pointer.button_clicked(egui::PointerButton::Middle),
                i.pointer.interact_pos(),
            )
        });
        let always = state.config.page_preview == PagePreview::Always;
        let tree = matches!(
            state.config.tree_hover_link,
            iron_sheets_core::config::TreeHoverLink::Both
                | iron_sheets_core::config::TreeHoverLink::Source
        );
        if !cmd && !always && !middle && !tree {
            return;
        }
        let Some(pos) = pos.filter(|p| {
            out.response.rect.contains(*p)
                && !out.embeds.iter().any(|r| r.contains(*p))
                && ui.clip_rect().contains(*p)
                && ui.rect_contains_pointer(out.response.rect)
        }) else {
            return;
        };
        let Some(spot) = out.at.spot(pos) else { return };
        let in_content = pos - out.origin;
        let hit = matches!(&self.probe, Some((p, v, k, _, at)) if *p == path && *v == doc.version && (*k == spot || *at == in_content));
        if !hit {
            let Some(byte) = out.at.byte_at(pos, &doc.text) else {
                return;
            };
            let link = any_link_at(state, doc, byte);
            self.probe = Some((path.clone(), doc.version, spot, link, in_content));
        }
        let Some(link) = self.probe.as_ref().and_then(|p| p.3.clone()) else {
            return;
        };
        if let Link::Wiki { note, heading } = &link {
            if !note.is_empty() && !clicked && !middle {
                let rect = egui::Rect::from_center_size(pos, egui::vec2(4.0, 18.0));
                let h = crate::preview::popup::LinkHover {
                    note: note.clone(),
                    heading: heading.clone(),
                    from: path.clone(),
                    rect,
                };
                if tree {
                    state.ui.page_popup.tree_hover =
                        Some((h.clone(), ui.ctx().cumulative_frame_nr()));
                }
                if cmd || always {
                    state.ui.page_popup.offer(h);
                }
            }
        }
        if !cmd && !middle {
            return;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if !clicked && !middle {
            return;
        }
        state.commands.push(follow(link, path, shift || middle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links() {
        let t = "see [[Plan#Goals|x]] and https://a.b/c. ok";
        assert_eq!(
            link_at(t, 8),
            Some(Link::Wiki {
                note: "Plan".into(),
                heading: Some("Goals".into())
            })
        );
        assert_eq!(link_at(t, 30), Some(Link::Url("https://a.b/c".into())));
        assert_eq!(link_at(t, 0), None);
    }

    #[test]
    fn link_at_keeps_block_ids() {
        for (t, note) in [("[[Plan#^abc|x]]", "Plan"), ("[[#^abc]]", "")] {
            assert_eq!(
                link_at(t, 3),
                Some(Link::Wiki {
                    note: note.into(),
                    heading: Some("^abc".into())
                })
            );
        }
    }

    #[test]
    fn link_at_covers_the_brackets_and_markdown_links() {
        let w = |n: &str, h: Option<&str>| {
            Some(Link::Wiki {
                note: n.into(),
                heading: h.map(Into::into),
            })
        };
        let t = "x![[img 1.png|200]] [[My Note 2#Sec 1]]";
        assert_eq!(link_at(t, 0), None);
        assert_eq!(link_at(t, 1), w("img 1.png", None), "on the !");
        assert_eq!(link_at(t, 3), w("img 1.png", None), "on the second [");
        assert_eq!(link_at(t, 21), w("My Note 2", Some("Sec 1")));
        assert_eq!(link_at("[[[x]]", 3), w("x", None));
        let m = "[a](my%20note%201.md#Sec%201) [b](<sub dir/v1.2 x.md#Sec 2>) [c](https://x.y) [d](#h) [e](n.md?q#h)";
        let ml = |at: usize| link_at(m, at).or_else(|| md_link_at(m, at));
        assert_eq!(ml(8), w("my note 1.md", Some("Sec 1")));
        assert_eq!(ml(40), w("sub dir/v1.2 x.md", Some("Sec 2")));
        assert_eq!(ml(1), w("my note 1.md", Some("Sec 1")), "the label");
        assert_eq!(ml(68), Some(Link::Url("https://x.y".into())));
        assert_eq!(ml(83), None, "a heading of this note");
        assert_eq!(ml(93), w("n.md", Some("h")));
        assert_eq!(
            link_at(m, 8),
            None,
            "Markdown links only through md_link_at"
        );
    }

    #[test]
    fn the_label_and_reference_links_lead_to_their_target() {
        let t = "ü [lä\u{301}bel 🎉](a.md#h) x\n    - [ref][R 1] [web] [w][] [no](\n[r  1]: <b c.md> \"t\"\n[w]: https://x.y\n[^f]: z";
        let note = |at: usize| note_link_at(t, at);
        let of = |s: &str| t.find(s).expect("in text");
        assert_eq!(note(of("bel")).as_deref(), Some("a.md"));
        assert_eq!(note(of("[l")).as_deref(), Some("a.md"));
        assert_eq!(note(of("ref")).as_deref(), Some("b c.md"));
        assert_eq!(
            md_link_at(t, of("w][")),
            Some(Link::Url("https://x.y".into()))
        );
        assert_eq!(note(of("web")), None, "no such reference");
        assert_eq!(note_link_at("    - [a](b.md)", 11).as_deref(), Some("b.md"));
        for at in 0..=t.len() {
            let _ = (md_link_at(t, at), link_at(t, at));
        }
        let t = "ü [Wéb x] [no] [x][no] \\[wéb x] - [ ] [[wéb x]] [wéb x](a.md)\n[wéb x]: b.md\n";
        let note = |s: &str| note_link_at(t, t.find(s).expect("in text"));
        assert_eq!(note("[Wéb").as_deref(), Some("b.md"));
        assert_eq!(note("éb x]").as_deref(), Some("b.md"));
        assert_eq!(note("no] [x"), None);
        assert_eq!(note("wéb x] -"), None, "escaped");
        assert_eq!(note("wéb x]]").as_deref(), Some("wéb x"), "a wiki link");
        assert_eq!(note("wéb x](").as_deref(), Some("a.md"));
        assert_eq!(note("wéb x]: b"), None, "the definition itself");
        for at in 0..=t.len() {
            let _ = md_link_at(t, at);
        }
    }

    #[test]
    fn note_link_at_wiki_embed_and_markdown() {
        let t = "a [[Plan#Goals|x]] ![[pic.png]] [m](sub/My%20Note.md#h) [[#Top]] https://x.y\nb";
        assert_eq!(note_link_at(t, 14).as_deref(), Some("Plan"));
        assert_eq!(note_link_at(t, 23).as_deref(), Some("pic.png"));
        assert_eq!(note_link_at(t, 40).as_deref(), Some("sub/My Note.md"));
        assert_eq!(note_link_at(t, 34).as_deref(), Some("sub/My Note.md"));
        assert_eq!(note_link_at(t, 62), None, "a heading of this note");
        assert_eq!(note_link_at(t, 72), None, "a web link");
        assert_eq!(note_link_at(t, t.len()), None);
        assert_eq!(note_link_at(t, 0), None);
    }

    #[test]
    fn the_label_around_the_caret_is_the_innermost_link() {
        let t = "x [a [b] [c](d) e](f) [g] (h)";
        let at = |s: &str| label_at(t, t.find(s).expect("there")).map(|r| &t[r]);
        assert_eq!(at("c]"), Some("c"));
        assert_eq!(at("b]"), Some("a [b] [c](d) e"));
        assert_eq!(at("e]"), Some("a [b] [c](d) e"));
        assert_eq!(at("[a"), Some("a [b] [c](d) e"));
        assert_eq!(at("g]"), None);
        assert_eq!(at("x "), None);
        let deep = format!("{}{}", "[a".repeat(20_000), "]".repeat(20_000));
        let t = std::time::Instant::now();
        assert_eq!(label_at(&deep, 40_000), None);
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }
}
