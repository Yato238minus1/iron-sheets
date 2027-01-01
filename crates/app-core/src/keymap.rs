use crate::command::{Command, CommandInfo, all_commands};
use crate::keys::{Key, Mods, Shortcut};
pub use crate::keys::{bindable, format_shortcut, parse_shortcut, shortcut_label};
use crate::tabs::Tabs;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::{AppConfig, ViewMode};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

pub struct EditorKey {
    pub id: &'static str,
    pub title: &'static str,
    pub default: Option<Shortcut>,
    pub extra: Option<Shortcut>,
}

const C: Mods = Mods::COMMAND;
pub static EDITOR_KEYS: &[EditorKey] = &[
    EditorKey {
        id: "editor.bold",
        title: crate::tr_noop!("Editor: bold"),
        default: Some(Shortcut::new(C.plus(Mods::SHIFT), Key::B)),
        extra: None,
    },
    EditorKey {
        id: "editor.italic",
        title: crate::tr_noop!("Editor: italic"),
        default: Some(Shortcut::new(C, Key::I)),
        extra: None,
    },
    EditorKey {
        id: "editor.link",
        title: crate::tr_noop!("Editor: insert link"),
        default: Some(Shortcut::new(C, Key::K)),
        extra: None,
    },
    EditorKey {
        id: "editor.code",
        title: crate::tr_noop!("Editor: inline code"),
        default: Some(Shortcut::new(C, Key::Backtick)),
        extra: None,
    },
    EditorKey {
        id: "editor.task",
        title: crate::tr_noop!("Editor: toggle checkbox"),
        default: None,
        extra: None,
    },
    EditorKey {
        id: "editor.line_up",
        title: crate::tr_noop!("Editor: move line up"),
        default: Some(Shortcut::new(C.plus(Mods::SHIFT), Key::ArrowUp)),
        extra: Some(Shortcut::new(Mods::ALT, Key::ArrowUp)),
    },
    EditorKey {
        id: "editor.line_down",
        title: crate::tr_noop!("Editor: move line down"),
        default: Some(Shortcut::new(C.plus(Mods::SHIFT), Key::ArrowDown)),
        extra: Some(Shortcut::new(Mods::ALT, Key::ArrowDown)),
    },
    EditorKey {
        id: "editor.dup_up",
        title: crate::tr_noop!("Editor: copy line up"),
        default: Some(Shortcut::new(Mods::ALT.plus(Mods::SHIFT), Key::ArrowUp)),
        extra: None,
    },
    EditorKey {
        id: "editor.dup_down",
        title: crate::tr_noop!("Editor: copy line down"),
        default: Some(Shortcut::new(Mods::ALT.plus(Mods::SHIFT), Key::ArrowDown)),
        extra: None,
    },
    EditorKey {
        id: "editor.cut",
        title: crate::tr_noop!("Editor: cut selection or line (Alt)"),
        default: Some(Shortcut::new(Mods::ALT, Key::X)),
        extra: None,
    },
    EditorKey {
        id: "editor.copy",
        title: crate::tr_noop!("Editor: copy selection or line (Alt)"),
        default: Some(Shortcut::new(Mods::ALT, Key::C)),
        extra: None,
    },
    EditorKey {
        id: "editor.find_next",
        title: crate::tr_noop!("Editor: find next"),
        default: Some(Shortcut::new(Mods::NONE, Key::F3)),
        extra: None,
    },
    EditorKey {
        id: "editor.replace",
        title: crate::tr_noop!("Editor: find and replace"),
        default: Some(Shortcut::new(C, Key::H)),
        extra: None,
    },
    EditorKey {
        id: "editor.replace_all",
        title: crate::tr_noop!("Find bar: replace all"),
        default: Some(Shortcut::new(C.plus(Mods::ALT), Key::Enter)),
        extra: None,
    },
    EditorKey {
        id: "editor.find_prev",
        title: crate::tr_noop!("Editor: find previous"),
        default: Some(Shortcut::new(Mods::SHIFT, Key::F3)),
        extra: None,
    },
    EditorKey {
        id: "editor.caret_above",
        title: crate::tr_noop!("Editor: add caret above"),
        default: Some(Shortcut::new(C.plus(Mods::ALT), Key::ArrowUp)),
        extra: None,
    },
    EditorKey {
        id: "editor.caret_below",
        title: crate::tr_noop!("Editor: add caret below"),
        default: Some(Shortcut::new(C.plus(Mods::ALT), Key::ArrowDown)),
        extra: None,
    },
    EditorKey {
        id: "editor.select_next",
        title: crate::tr_noop!("Editor: select next occurrence"),
        default: Some(Shortcut::new(C, Key::D)),
        extra: None,
    },
    EditorKey {
        id: "editor.select_all",
        title: crate::tr_noop!("Editor: select all occurrences"),
        default: Some(Shortcut::new(C.plus(Mods::SHIFT), Key::L)),
        extra: None,
    },
    EditorKey {
        id: "editor.undo_caret",
        title: crate::tr_noop!("Editor: undo last cursor"),
        default: Some(Shortcut::new(C, Key::U)),
        extra: None,
    },
    EditorKey {
        id: "editor.complete",
        title: crate::tr_noop!("Editor: trigger completion"),
        default: Some(Shortcut::new(C, Key::Space)),
        extra: None,
    },
    EditorKey {
        id: "editor.follow_link",
        title: crate::tr_noop!("Editor: follow the link at the caret (Shift: new tab)"),
        default: Some(Shortcut::new(Mods::ALT, Key::Enter)),
        extra: None,
    },
];

pub const FIXED_KEYS: &[(&str, &str)] = &[
    (
        crate::tr_noop!("Enter"),
        crate::tr_noop!("Continue list / quote, or accept autocomplete"),
    ),
    (
        crate::tr_noop!("Enter / Shift+Enter in the replace field"),
        crate::tr_noop!("Replace and go to the next match / go to the previous match"),
    ),
    (
        crate::tr_noop!("Tab / Shift+Tab"),
        crate::tr_noop!("Indent / outdent list item, next / previous table cell"),
    ),
    (
        crate::tr_noop!("Ctrl+click"),
        crate::tr_noop!("Follow link under the pointer (Shift flips the new-tab choice)"),
    ),
    (crate::tr_noop!("Alt+click"), crate::tr_noop!("Add a caret")),
    (
        crate::tr_noop!("Escape with several carets"),
        crate::tr_noop!("Keep only the primary caret"),
    ),
];

pub fn markdown_only(id: &str) -> bool {
    matches!(
        id,
        "editor.bold" | "editor.italic" | "editor.link" | "editor.code" | "editor.task"
    )
}

pub fn changes_text(id: &str) -> bool {
    markdown_only(id)
        || matches!(
            id,
            "editor.line_up" | "editor.line_down" | "editor.dup_up" | "editor.dup_down"
        )
}

pub fn id_and_title(entry: usize) -> (&'static str, &'static str) {
    let cmds = all_commands();
    match cmds.get(entry) {
        Some(c) => (c.id, c.title),
        None => {
            let e = &EDITOR_KEYS[entry - cmds.len()];
            (e.id, e.title)
        }
    }
}

pub fn command_of(entry: usize, tabs: &Tabs) -> Option<Command> {
    if let Some(c) = all_commands().get(entry) {
        return (c.make)(tabs);
    }
    let (id, _) = id_and_title(entry);
    let tab = tabs.active_tab()?;
    let kind = FileKind::from_path(&tab.path);
    let fits = !kind.is_viewed() && (kind == FileKind::Markdown || !markdown_only(id));
    let editor = match tab.view {
        ViewMode::Preview => false,
        ViewMode::Split => tab.split_shown.0,
        _ => true,
    };
    (fits && editor).then_some(Command::EditorKey(id))
}

pub fn editor_index(id: &str) -> Option<usize> {
    EDITOR_KEYS.iter().position(|e| e.id == id)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Command(usize),
    Editor(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Defaults {
    items: [Shortcut; 2],
    len: u8,
}

impl Defaults {
    pub fn new(first: Option<Shortcut>, second: Option<Shortcut>) -> Defaults {
        let filler = Shortcut::new(Mods::NONE, Key::Escape);
        match (first, second) {
            (Some(a), Some(b)) => Defaults {
                items: [a, b],
                len: 2,
            },
            (Some(a), None) | (None, Some(a)) => Defaults {
                items: [a, filler],
                len: 1,
            },
            (None, None) => Defaults {
                items: [filler, filler],
                len: 0,
            },
        }
    }

    pub fn as_slice(&self) -> &[Shortcut] {
        &self.items[..self.len as usize]
    }
}

impl IntoIterator for Defaults {
    type Item = Shortcut;
    type IntoIter = std::iter::Take<std::array::IntoIter<Shortcut, 2>>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter().take(self.len as usize)
    }
}

pub struct Entry {
    pub id: &'static str,
    pub title: &'static str,
    pub scope: Scope,
    pub default: Defaults,
}

pub struct Keymap {
    pub entries: Vec<Entry>,
    pub bindings: Vec<Vec<Shortcut>>,
    lookup: FxHashMap<(u8, Key), (usize, Shortcut)>,
    hints: Vec<String>,
    pub conflicts: Vec<(String, Vec<usize>)>,
    pub warnings: Vec<String>,
    pub off: Vec<bool>,
}

const RETIRED: &[&str] = &["collab.copy_ticket"];

impl Keymap {
    pub fn defaults() -> Keymap {
        Self::build(&BTreeMap::new())
    }

    pub fn of(config: &AppConfig) -> Keymap {
        Self::build_without(&config.keybindings, Self::off_in(config))
    }

    pub fn off_in(config: &AppConfig) -> Vec<bool> {
        let commands = all_commands().iter();
        let editor = EDITOR_KEYS.iter().map(|_| false);
        commands
            .map(|c| crate::command::hidden(config, c.id))
            .chain(editor)
            .collect()
    }

    pub fn build(overrides: &BTreeMap<String, Vec<String>>) -> Keymap {
        Self::build_without(
            overrides,
            vec![false; all_commands().len() + EDITOR_KEYS.len()],
        )
    }

    fn build_without(overrides: &BTreeMap<String, Vec<String>>, off: Vec<bool>) -> Keymap {
        let mut entries: Vec<Entry> = all_commands()
            .iter()
            .enumerate()
            .map(|(i, c): (usize, &CommandInfo)| Entry {
                id: c.id,
                title: c.title,
                scope: Scope::Command(i),
                default: Defaults::new(c.shortcut, c.extra_shortcut),
            })
            .collect();
        entries.extend(EDITOR_KEYS.iter().enumerate().map(|(i, e)| Entry {
            id: e.id,
            title: e.title,
            scope: Scope::Editor(i),
            default: Defaults::new(e.default, e.extra),
        }));
        let mut warnings = Vec::new();
        let mut bindings: Vec<Vec<Shortcut>> = Vec::with_capacity(entries.len());
        for e in &entries {
            let b = match overrides.get(e.id) {
                Some(list) => {
                    let mut v = Vec::new();
                    for s in list {
                        match parse_shortcut(s).and_then(|k| {
                            bindable(&k)
                                .map(|()| k)
                                .map_err(|m| crate::i18n::tr(m).to_string())
                        }) {
                            Ok(k) if !v.contains(&k) => v.push(k),
                            Ok(_) => {}
                            Err(m) => warnings.push(format!("{}: {m}", e.id)),
                        }
                    }
                    v
                }
                None => e.default.into_iter().collect(),
            };
            bindings.push(b);
        }
        for k in overrides.keys() {
            if !entries.iter().any(|e| e.id == k) && !RETIRED.contains(&k.as_str()) {
                warnings.push(crate::i18n::fill(
                    crate::i18n::tr("unknown command \"{id}\" in keybindings"),
                    &[("id", k)],
                ));
            }
        }
        let mut lookup: FxHashMap<(u8, Key), (usize, Shortcut)> = FxHashMap::default();
        let mut by_shortcut: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let order = (0..bindings.len())
            .filter(|&i| overrides.contains_key(entries[i].id))
            .chain((0..bindings.len()).filter(|&i| !overrides.contains_key(entries[i].id)));
        for i in order.filter(|&i| !off[i]) {
            for s in &bindings[i] {
                let g = by_shortcut.entry(format_shortcut(s)).or_default();
                if !g.contains(&i) {
                    g.push(i);
                }
                lookup.entry((s.mods.bits(), s.key)).or_insert((i, *s));
            }
        }
        let conflicts = by_shortcut
            .into_iter()
            .filter(|(_, v)| v.len() > 1)
            .collect();
        let hints = bindings
            .iter()
            .map(|b| b.first().map(shortcut_label).unwrap_or_default())
            .collect();
        Keymap {
            entries,
            bindings,
            lookup,
            hints,
            conflicts,
            warnings,
            off,
        }
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.id == id)
    }

    pub fn relabel(&mut self) {
        for (h, b) in self.hints.iter_mut().zip(&self.bindings) {
            *h = b.first().map(shortcut_label).unwrap_or_default();
        }
    }

    pub fn hint(&self, cmd_index: usize) -> &str {
        self.hints.get(cmd_index).map_or("", String::as_str)
    }

    pub fn is_default(&self, entry: usize) -> bool {
        self.bindings[entry].as_slice() == self.entries[entry].default.as_slice()
    }

    pub fn in_conflict(&self, entry: usize) -> bool {
        self.conflicts.iter().any(|(_, v)| v.contains(&entry))
    }

    pub fn others_with(&self, s: &Shortcut, except: usize) -> Vec<usize> {
        let b = s.mods.bits();
        (0..self.entries.len())
            .filter(|&i| {
                i != except
                    && !self.off[i]
                    && self.bindings[i]
                        .iter()
                        .any(|x| x.mods.bits() == b && x.key == s.key)
            })
            .collect()
    }

    pub fn editor_bindings(&self, id: &str) -> &[Shortcut] {
        match editor_index(id).map(|i| all_commands().len() + i) {
            Some(i) => &self.bindings[i],
            None => &[],
        }
    }

    pub fn lookup(&self, key: Key, mods: Mods) -> Option<Hit> {
        let b = mods.bits();
        let cmd = b & (CMD | CTRL);
        let altgr = cfg!(windows) && b & CMD != 0 && b & ALT != 0;
        for extra in [ALT | SHIFT, ALT, SHIFT, 0] {
            if extra & !b != 0 || (altgr && extra & ALT == 0) {
                continue;
            }
            if let Some((idx, sc)) = self.lookup.get(&(extra | cmd, key)).copied() {
                if let Scope::Command(c) = self.entries[idx].scope {
                    return Some(Hit {
                        command: c,
                        binding: sc,
                    });
                }
                return None;
            }
        }
        None
    }

    pub fn dispatch(&self, presses: &[Shortcut]) -> Vec<Hit> {
        presses
            .iter()
            .filter_map(|p| self.lookup(p.key, p.mods))
            .collect()
    }
}

const ALT: u8 = 1;
const SHIFT: u8 = 2;
const CMD: u8 = 4;
const CTRL: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub command: usize,
    pub binding: Shortcut,
}

#[derive(Clone, Copy)]
pub enum Captured {
    Nothing,
    Cancelled,
    Key(Shortcut),
}

impl Captured {
    pub fn from_press(press: Shortcut) -> Captured {
        let sc = Shortcut::new(press.mods.normalized(), press.key);
        if press.key == Key::Escape && sc.mods.is_empty() {
            Captured::Cancelled
        } else {
            Captured::Key(sc)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_have_no_conflicts_or_warnings() {
        let k = Keymap::defaults();
        assert!(k.conflicts.is_empty(), "{:?}", k.conflicts);
        assert!(k.warnings.is_empty());
        let mut ids: Vec<_> = k.entries.iter().map(|e| e.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), k.entries.len(), "duplicate command ids");
    }

    #[test]
    fn overrides_conflicts_and_bad_strings() {
        let mut o = BTreeMap::new();
        o.insert(
            "file.save".to_string(),
            vec!["Ctrl+Q".to_string(), "bogus+".to_string()],
        );
        o.insert("file.save_all".to_string(), vec!["Ctrl+Q".to_string()]);
        o.insert("nope".to_string(), vec![]);
        o.insert(
            "collab.copy_ticket".to_string(),
            vec!["Ctrl+Alt+T".to_string()],
        );
        o.insert("view.perf".to_string(), vec![]);
        let k = Keymap::build(&o);
        assert_eq!(k.conflicts.len(), 1);
        assert_eq!(k.conflicts[0].0, "Ctrl+Q");
        assert_eq!(k.warnings.len(), 2);
        let perf = k.index_of("view.perf").unwrap();
        assert!(k.bindings[perf].is_empty() && !k.is_default(perf));
        assert!(!k.lookup.contains_key(&(CMD, Key::S)));
    }

    #[test]
    fn every_default_binding_roundtrips_through_its_string() {
        let k = Keymap::defaults();
        let mut n = 0;
        for (i, e) in k.entries.iter().enumerate() {
            for b in &k.bindings[i] {
                let text = format_shortcut(b);
                assert_eq!(
                    parse_shortcut(&text).as_ref(),
                    Ok(&Shortcut::new(b.mods.normalized(), b.key)),
                    "{} {text}",
                    e.id
                );
                assert!(bindable(b).is_ok(), "{} {text} not bindable", e.id);
                n += 1;
            }
        }
        assert!(n >= 20, "{n} default bindings");
        let save = k.index_of("file.save").unwrap();
        assert_eq!(k.hint(save), "Ctrl+S");
    }

    fn press(key: Key, mods: Mods) -> Shortcut {
        Shortcut::new(mods, key)
    }

    #[test]
    fn lookup_finds_commands_most_specific_first() {
        let k = Keymap::defaults();
        let idx = |id: &str| all_commands().iter().position(|c| c.id == id).unwrap();
        assert_eq!(
            k.lookup(Key::S, Mods::COMMAND).map(|h| h.command),
            Some(idx("file.save"))
        );
        assert_eq!(
            k.lookup(Key::S, Mods::COMMAND | Mods::CTRL)
                .map(|h| h.command),
            Some(idx("file.save"))
        );
        assert_eq!(
            k.lookup(Key::F, Mods::COMMAND | Mods::SHIFT)
                .map(|h| h.command),
            Some(idx("edit.search"))
        );
        assert_eq!(
            k.lookup(Key::F, Mods::COMMAND).map(|h| h.command),
            Some(idx("edit.find"))
        );
        assert_eq!(
            k.lookup(Key::F, Mods::COMMAND | Mods::ALT)
                .map(|h| h.command),
            (!cfg!(windows)).then(|| idx("edit.find"))
        );
        assert_eq!(
            k.lookup(Key::F12, Mods::NONE).map(|h| h.command),
            Some(idx("view.perf"))
        );
        assert!(k.lookup(Key::S, Mods::NONE).is_none());
        assert!(k.lookup(Key::B, Mods::COMMAND | Mods::SHIFT).is_none());
        assert_eq!(
            k.lookup(Key::B, Mods::COMMAND).map(|h| h.command),
            Some(idx("view.sidebar"))
        );
        assert_eq!(
            k.lookup(Key::Backslash, Mods::COMMAND).map(|h| h.command),
            Some(idx("view.sidebar"))
        );
        assert_eq!(
            k.lookup(Key::F2, Mods::NONE).map(|h| h.command),
            Some(idx("file.rename"))
        );
        assert!(k.dispatch(&[]).is_empty());
        let hits = k.dispatch(&[press(Key::S, Mods::COMMAND), press(Key::N, Mods::COMMAND)]);
        assert_eq!(
            hits.iter().map(|h| h.command).collect::<Vec<_>>(),
            vec![idx("file.save"), idx("file.new_note")]
        );
        assert_eq!(hits[0].binding, press(Key::S, Mods::COMMAND));
    }

    #[test]
    fn zoom_defaults_on_german_and_us_keyboards() {
        let k = Keymap::defaults();
        let idx = |id: &str| all_commands().iter().position(|c| c.id == id).unwrap();
        let (zin, zout, zres) = (
            idx("view.zoom_in"),
            idx("view.zoom_out"),
            idx("view.zoom_reset"),
        );
        assert_eq!(
            k.lookup(Key::Plus, Mods::COMMAND).map(|h| h.command),
            Some(zin)
        );
        assert_eq!(
            k.lookup(Key::Plus, Mods::COMMAND | Mods::SHIFT)
                .map(|h| h.command),
            Some(zin)
        );
        assert_eq!(
            k.lookup(Key::Equals, Mods::COMMAND).map(|h| h.command),
            Some(zin)
        );
        assert_eq!(
            k.lookup(Key::Equals, Mods::COMMAND | Mods::SHIFT)
                .map(|h| h.command),
            Some(zin)
        );
        assert_eq!(
            k.lookup(Key::Equals, Mods::CTRL | Mods::SHIFT)
                .map(|h| h.command),
            Some(zin)
        );
        assert_eq!(
            k.lookup(Key::Minus, Mods::COMMAND).map(|h| h.command),
            Some(zout)
        );
        assert_eq!(
            k.lookup(Key::Num0, Mods::COMMAND).map(|h| h.command),
            Some(zres)
        );
        assert_eq!(
            k.lookup(Key::Equals, Mods::COMMAND | Mods::SHIFT)
                .map(|h| h.binding),
            Some(press(Key::Equals, Mods::COMMAND))
        );
        assert_eq!(
            k.bindings[zin],
            vec![
                press(Key::Plus, Mods::COMMAND),
                press(Key::Equals, Mods::COMMAND)
            ]
        );
        assert_eq!(k.bindings[zres], vec![press(Key::Num0, Mods::COMMAND)]);
        assert!(k.is_default(zin) && k.is_default(zres));
        assert_eq!(k.hint(zres), "Ctrl+0");
        let altgr0 = k
            .lookup(Key::Num0, Mods::CTRL | Mods::ALT)
            .map(|h| h.command);
        assert_eq!(altgr0, if cfg!(windows) { None } else { Some(zres) });
        assert_eq!(k.hint(zin), "Ctrl+Plus");
        assert!(k.conflicts.is_empty());
    }

    #[test]
    #[cfg(feature = "terminal")]
    fn new_terminal_has_a_key_for_us_and_german_layouts() {
        let k = Keymap::defaults();
        for (key, mods) in [
            (Key::Backtick, Mods::COMMAND | Mods::SHIFT),
            (Key::Semicolon, Mods::COMMAND),
        ] {
            let hit = k.lookup(key, mods).expect("bound");
            assert_eq!(all_commands()[hit.command].id, "term.new");
        }
    }

    #[test]
    fn ctrl_t_opens_a_new_tab_and_ctrl_shift_t_reopens() {
        let k = Keymap::defaults();
        let idx = |id: &str| all_commands().iter().position(|c| c.id == id).unwrap();
        assert_eq!(
            k.lookup(Key::T, Mods::COMMAND).map(|h| h.command),
            Some(idx("tab.new"))
        );
        assert_eq!(
            k.lookup(Key::T, Mods::COMMAND | Mods::SHIFT)
                .map(|h| h.command),
            Some(idx("tab.reopen"))
        );
    }

    #[test]
    #[cfg(feature = "webview")]
    fn ctrl_shift_o_opens_a_new_browser_tab() {
        let k = Keymap::defaults();
        let hit = k
            .lookup(Key::O, Mods::COMMAND | Mods::SHIFT)
            .expect("bound");
        assert_eq!(all_commands()[hit.command].id, "web.new");
        let cmd = (all_commands()[hit.command].make)(&Default::default());
        assert!(
            matches!(&cmd, Some(crate::command::Command::OpenWeb { url, new_tab: true }) if url.is_empty()),
            "{cmd:?}"
        );
        let web = k.index_of("web.new").expect("listed");
        assert!(k.is_default(web) && k.hint(web) == "Ctrl+Shift+O");
        let k = Keymap::build(&BTreeMap::from([(
            "web.new".to_string(),
            vec!["Ctrl+Alt+B".to_string()],
        )]));
        assert_eq!(
            k.lookup(Key::B, Mods::COMMAND | Mods::ALT)
                .map(|h| all_commands()[h.command].id),
            Some("web.new")
        );
        assert_eq!(
            k.lookup(Key::O, Mods::COMMAND | Mods::SHIFT)
                .map(|h| all_commands()[h.command].id),
            Some("file.quick_open")
        );
    }

    #[test]
    #[cfg(not(feature = "webview"))]
    fn no_browser_tab_entry_without_the_feature() {
        assert!(Keymap::defaults().index_of("web.new").is_none());
    }

    #[test]
    fn editor_bindings_and_others_with() {
        let k = Keymap::defaults();
        assert_eq!(
            k.editor_bindings("editor.bold"),
            &[press(Key::B, Mods::COMMAND | Mods::SHIFT)]
        );
        assert!(k.editor_bindings("nope").is_empty());
        let save = k.index_of("file.save").unwrap();
        let bold = k.index_of("editor.bold").unwrap();
        assert_eq!(
            k.others_with(&press(Key::B, Mods::COMMAND | Mods::SHIFT), save),
            vec![bold]
        );
        assert!(
            k.others_with(&press(Key::B, Mods::COMMAND | Mods::SHIFT), bold)
                .is_empty()
        );
    }

    #[test]
    fn alt_editor_keys_have_defaults_and_never_reach_global_commands() {
        let k = Keymap::defaults();
        assert!(k.conflicts.is_empty(), "{:?}", k.conflicts);
        let (a, as_) = (Mods::ALT, Mods::ALT | Mods::SHIFT);
        assert_eq!(
            k.editor_bindings("editor.line_up"),
            &[
                press(Key::ArrowUp, Mods::COMMAND | Mods::SHIFT),
                press(Key::ArrowUp, a)
            ]
        );
        assert_eq!(
            k.editor_bindings("editor.line_down"),
            &[
                press(Key::ArrowDown, Mods::COMMAND | Mods::SHIFT),
                press(Key::ArrowDown, a)
            ]
        );
        assert_eq!(
            k.editor_bindings("editor.dup_up"),
            &[press(Key::ArrowUp, as_)]
        );
        assert_eq!(
            k.editor_bindings("editor.dup_down"),
            &[press(Key::ArrowDown, as_)]
        );
        assert_eq!(k.editor_bindings("editor.cut"), &[press(Key::X, a)]);
        assert_eq!(k.editor_bindings("editor.copy"), &[press(Key::C, a)]);
        let ca = Mods::COMMAND | Mods::ALT;
        assert_eq!(
            k.editor_bindings("editor.caret_above"),
            &[press(Key::ArrowUp, ca)]
        );
        assert_eq!(
            k.editor_bindings("editor.caret_below"),
            &[press(Key::ArrowDown, ca)]
        );
        assert_eq!(
            k.editor_bindings("editor.select_next"),
            &[press(Key::D, Mods::COMMAND)]
        );
        assert!(
            k.lookup(Key::D, Mods::COMMAND).is_none() && k.lookup(Key::ArrowUp, ca).is_none(),
            "the editor's, not a global command"
        );
        for key in [Key::ArrowUp, Key::ArrowDown, Key::X, Key::C] {
            for m in [a, as_] {
                assert!(k.lookup(key, m).is_none(), "{key:?} {m:?}");
            }
        }
        let idx = |id: &str| all_commands().iter().position(|c| c.id == id).unwrap();
        assert_eq!(
            k.lookup(Key::ArrowLeft, a).map(|h| h.command),
            Some(idx("nav.back"))
        );
        assert_eq!(
            k.lookup(Key::Z, a).map(|h| h.command),
            Some(idx("view.wrap"))
        );
    }

    #[test]
    fn capture_cancels_on_plain_escape_only() {
        assert!(matches!(
            Captured::from_press(press(Key::Escape, Mods::NONE)),
            Captured::Cancelled
        ));
        assert!(matches!(
            Captured::from_press(press(Key::Escape, Mods::SHIFT)),
            Captured::Key(_)
        ));
        assert!(
            matches!(Captured::from_press(press(Key::K, Mods::COMMAND)), Captured::Key(s) if s == press(Key::K, Mods::COMMAND))
        );
    }

    #[test]
    fn a_users_binding_wins_over_another_commands_default() {
        let idx = |id: &str| all_commands().iter().position(|c| c.id == id).expect(id);
        let mut o = BTreeMap::new();
        o.insert("edit.find".to_string(), vec!["Ctrl+S".to_string()]);
        let k = Keymap::build(&o);
        assert_eq!(
            k.lookup(Key::S, Mods::COMMAND).map(|h| h.command),
            Some(idx("edit.find"))
        );
        assert!(
            k.conflicts
                .iter()
                .any(|(s, v)| s.contains('S') && v.len() == 2),
            "still listed as a conflict"
        );
    }
}
