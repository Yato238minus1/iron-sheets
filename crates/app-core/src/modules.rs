use crate::command::Command;
use crate::platform::Waker;
use iron_sheets_core::config::AppConfig;
use iron_sheets_core::watch::FsEvent;
use iron_sheets_md::highlight::Tok;
use std::any::Any;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecoStyle {
    Squiggle,
    Underline,
    Highlight,
    VirtualLink,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineTag {
    pub text: String,
    pub color: Option<[u8; 4]>,
    pub bg: Option<[u8; 4]>,
    pub cmd: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DecoExtra {
    pub fg: Option<[u8; 4]>,
    pub bg: Option<[u8; 4]>,
    pub underline_color: Option<[u8; 4]>,
    pub border_color: Option<[u8; 4]>,
    pub glow_color: Option<[u8; 4]>,
    pub glow_radius: f32,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub inline_before: Option<InlineTag>,
    pub inline_after: Option<InlineTag>,
    pub glyph_replace: Option<String>,
    pub surfaces: u8,
    pub tooltip: Option<String>,
}

pub const SURFACE_SOURCE: u8 = 1;
pub const SURFACE_LIVE: u8 = 2;
pub const SURFACE_PREVIEW: u8 = 4;
pub const SURFACES_LISTED: u8 = 0x80;

#[derive(Clone, Debug, PartialEq)]
pub struct Deco {
    pub range: Range<usize>,
    pub style: DecoStyle,
    pub extra: Option<Box<DecoExtra>>,
}

impl Deco {
    pub fn new(range: Range<usize>, style: DecoStyle) -> Self {
        Self {
            range,
            style,
            extra: None,
        }
    }

    pub fn shown_on(&self, surface: u8) -> bool {
        self.extra
            .as_ref()
            .is_none_or(|x| x.surfaces == 0 || x.surfaces & surface & !SURFACES_LISTED != 0)
    }
}

pub fn skipped(tok: Tok) -> bool {
    matches!(
        tok,
        Tok::Code
            | Tok::HighlightCode
            | Tok::CodeFence
            | Tok::CodeBlock
            | Tok::LinkUrl
            | Tok::WikiLink
            | Tok::Image
            | Tok::Math
            | Tok::Tag
            | Tok::FrontMatter
            | Tok::Footnote
            | Tok::Escape
            | Tok::Comment
    ) || tok.is_html()
}

pub fn skip_ranges(
    spans: &[(u32, Tok)],
    span_start: usize,
    from: usize,
    to: usize,
    out: &mut Vec<Range<usize>>,
) {
    out.clear();
    let mut at = span_start;
    for &(len, tok) in spans {
        let end = at + len as usize;
        if end > from && at < to && skipped(tok) {
            let (a, b) = (at.max(from) - from, end.min(to) - from);
            match out.last_mut() {
                Some(l) if l.end == a => l.end = b,
                _ => out.push(a..b),
            }
        }
        at = end;
        if at >= to {
            break;
        }
    }
}

pub struct ModuleCx<'a> {
    pub waker: &'a Arc<dyn Waker>,
    pub commands: &'a mut Vec<Command>,
}

pub trait Module: Send {
    fn id(&self) -> &'static str;
    fn start(&mut self, _cx: &mut ModuleCx) {}
    fn on_doc_changed(&mut self, _path: &Path, _version: u64) {}
    fn on_save(&mut self, _path: &Path) {}
    fn on_workspace_roots(&mut self, _roots: &[PathBuf]) {}
    fn on_focus_gained(&mut self) {}
    fn on_fs_event(&mut self, _evs: &[FsEvent]) {}
    fn on_command(&mut self, _id: &str, _path: &Path, _arg: &str, _cx: &mut ModuleCx) {}
    fn poll(&mut self) -> bool {
        false
    }
    fn in_flight(&self) -> usize {
        0
    }
    fn decorate(
        &self,
        _path: &Path,
        _text: &str,
        _skip: &[Range<usize>],
        _out: &mut Vec<Deco>,
    ) -> bool {
        false
    }
    fn decorate_in(
        &self,
        path: &Path,
        text: &str,
        skip: &[Range<usize>],
        _quote_callout: &dyn Fn() -> bool,
        out: &mut Vec<Deco>,
    ) -> bool {
        self.decorate(path, text, skip, out)
    }
    fn epoch(&self) -> u64 {
        0
    }
    fn generation(&self) -> u64 {
        0
    }
    fn take_notice(&mut self) -> Option<String> {
        None
    }
    fn as_any(&self) -> Option<&dyn Any> {
        None
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        None
    }
}

pub struct Def {
    pub id: &'static str,
    pub on: fn(&AppConfig) -> bool,
    pub make: fn() -> Box<dyn Module>,
}

#[cfg(feature = "kanban")]
pub const KANBAN: &str = "kanban";

#[cfg(feature = "kanban")]
struct Kanban;
#[cfg(feature = "kanban")]
impl Module for Kanban {
    fn id(&self) -> &'static str {
        KANBAN
    }
}

#[cfg(feature = "codehl")]
pub const CODEHL: &str = "codehl";

#[cfg(feature = "codehl")]
struct CodeHl;
#[cfg(feature = "codehl")]
impl Module for CodeHl {
    fn id(&self) -> &'static str {
        CODEHL
    }
}

pub const LIGATURES: &str = "ligatures";

struct Ligatures;
impl Module for Ligatures {
    fn id(&self) -> &'static str {
        LIGATURES
    }
}

#[cfg(feature = "git")]
pub const GIT: &str = "git";

#[cfg(feature = "calendar")]
pub const CALENDAR: &str = "calendar";

#[cfg(feature = "calendar")]
struct Calendar;
#[cfg(feature = "calendar")]
impl Module for Calendar {
    fn id(&self) -> &'static str {
        CALENDAR
    }
}

#[cfg(feature = "spell")]
pub const SPELL: &str = "spell";

#[cfg(feature = "plugins")]
pub const PLUGINS: &str = "plugins";

pub const VLINKS: &str = "vlinks";

pub static DEFS: &[Def] = &[
    #[cfg(feature = "kanban")]
    Def {
        id: KANBAN,
        on: |c| c.module_kanban,
        make: || Box::new(Kanban),
    },
    #[cfg(feature = "codehl")]
    Def {
        id: CODEHL,
        on: |c| c.module_codehl,
        make: || Box::new(CodeHl),
    },
    Def {
        id: LIGATURES,
        on: |c| c.module_ligatures,
        make: || Box::new(Ligatures),
    },
    #[cfg(feature = "git")]
    Def {
        id: GIT,
        on: |c| c.module_git,
        make: || Box::new(crate::git::GitModule::new()),
    },
    #[cfg(feature = "calendar")]
    Def {
        id: CALENDAR,
        on: |c| c.module_calendar,
        make: || Box::new(Calendar),
    },
    #[cfg(feature = "spell")]
    Def {
        id: SPELL,
        on: |c| c.module_spell,
        make: || Box::new(crate::spell::SpellModule::new()),
    },
    #[cfg(feature = "plugins")]
    Def {
        id: PLUGINS,
        on: |c| c.module_plugins,
        make: || Box::new(crate::plugins::PluginHost::default()),
    },
    Def {
        id: VLINKS,
        on: |c| c.module_vlinks,
        make: || Box::new(crate::vlinks::VLinks::default()),
    },
];

pub struct Switch {
    pub on: fn(&AppConfig) -> bool,
    pub ids: &'static [&'static str],
}

pub static SWITCHES: &[Switch] = &[
    Switch {
        on: |c| c.module_live,
        ids: &["view.live"],
    },
    Switch {
        on: |c| c.module_git,
        ids: &["git.", "view.git"],
    },
    Switch {
        on: |c| c.module_calendar,
        ids: &["calendar.", "view.calendar", "note.insert_template"],
    },
    Switch {
        on: |c| c.module_spell,
        ids: &["edit.spell_fix"],
    },
    Switch {
        on: |c| c.module_plugins,
        ids: &["plugins.", "view.plugins"],
    },
    Switch {
        on: |c| c.module_vlinks,
        ids: &["vlinks."],
    },
    Switch {
        on: |c| c.module_collab,
        ids: &["collab.", "view.collab"],
    },
    Switch {
        on: |c| c.module_graph,
        ids: &["view.graph"],
    },
    Switch {
        on: |c| c.module_terminal,
        ids: &["term."],
    },
    Switch {
        on: |c| c.module_webview,
        ids: &["web."],
    },
    Switch {
        on: |c| c.module_excalidraw,
        ids: &["excalidraw."],
    },
    Switch {
        on: |c| c.render_d2,
        ids: &["d2."],
    },
    Switch {
        on: |c| c.newtab_random_note,
        ids: &["file.random_note"],
    },
];

pub fn view_off(config: &AppConfig, view: crate::state::SidebarView) -> bool {
    let is = |id: &&str| id.strip_prefix("view.") == Some(view.id());
    let mut switches = SWITCHES.iter();
    switches.any(|s| s.ids.iter().any(is) && !(s.on)(config))
}

impl Switch {
    pub fn covers(&self, id: &str) -> bool {
        self.ids
            .iter()
            .any(|p| id == *p || (p.ends_with('.') && id.starts_with(p)))
    }
}

#[derive(Default)]
pub struct Registry {
    mods: Vec<Box<dyn Module>>,
    live: bool,
    last_doc: Option<(PathBuf, u64)>,
    roots: Vec<PathBuf>,
}

impl Registry {
    pub fn any(&self) -> bool {
        !self.mods.is_empty()
    }

    pub fn enabled(&self, id: &str) -> bool {
        self.mods.iter().any(|m| m.id() == id)
    }

    pub fn decorates(&self) -> bool {
        let ids: &[&str] = &[
            #[cfg(feature = "spell")]
            SPELL,
            #[cfg(feature = "plugins")]
            PLUGINS,
            VLINKS,
        ];
        ids.iter().any(|id| self.enabled(id))
    }

    pub fn enable(&mut self, mut m: Box<dyn Module>, cx: &mut ModuleCx) {
        if self.enabled(m.id()) {
            return;
        }
        if !self.roots.is_empty() {
            m.on_workspace_roots(&self.roots);
        }
        if self.live {
            m.start(cx);
        }
        self.mods.push(m);
        self.last_doc = None;
    }

    pub fn disable(&mut self, id: &str) {
        self.mods.retain(|m| m.id() != id);
    }

    pub fn sync(&mut self, defs: &[Def], config: &AppConfig, cx: &mut ModuleCx) -> bool {
        let mut changed = false;
        for d in defs {
            match ((d.on)(config), self.enabled(d.id)) {
                (true, false) => self.enable((d.make)(), cx),
                (false, true) => self.disable(d.id),
                _ => continue,
            }
            changed = true;
        }
        changed
    }

    pub fn go_live(&mut self, cx: &mut ModuleCx) {
        self.live = true;
        self.mods.iter_mut().for_each(|m| m.start(cx));
    }

    pub fn set_roots(&mut self, roots: &[PathBuf]) {
        self.roots = roots.to_vec();
        for m in &mut self.mods {
            m.on_workspace_roots(&self.roots);
        }
    }

    pub fn frame(&mut self, active_doc: Option<(&Path, u64)>) -> bool {
        if self.mods.is_empty() {
            return false;
        }
        if let Some((p, v)) = active_doc {
            if self
                .last_doc
                .as_ref()
                .is_none_or(|(lp, lv)| lp != p || *lv != v)
            {
                self.last_doc = Some((p.to_path_buf(), v));
                self.mods.iter_mut().for_each(|m| m.on_doc_changed(p, v));
            }
        }
        self.mods.iter_mut().fold(false, |r, m| m.poll() | r)
    }

    pub fn on_save(&mut self, path: &Path) {
        self.mods.iter_mut().for_each(|m| m.on_save(path));
    }

    pub fn on_focus_gained(&mut self) {
        self.mods.iter_mut().for_each(|m| m.on_focus_gained());
    }

    pub fn on_fs_event(&mut self, evs: &[FsEvent]) {
        self.mods.iter_mut().for_each(|m| m.on_fs_event(evs));
    }

    pub fn on_command(&mut self, id: &str, path: &Path, arg: &str, cx: &mut ModuleCx) {
        self.mods
            .iter_mut()
            .for_each(|m| m.on_command(id, path, arg, cx));
    }

    pub fn in_flight(&self) -> usize {
        self.mods.iter().map(|m| m.in_flight()).sum()
    }

    pub fn decorate_all(
        &self,
        path: &Path,
        text: &str,
        skip: &[Range<usize>],
        quote_callout: &dyn Fn() -> bool,
        out: &mut Vec<Deco>,
    ) -> bool {
        self.mods.iter().fold(false, |p, m| {
            m.decorate_in(path, text, skip, quote_callout, out) | p
        })
    }

    pub fn epoch(&self) -> u64 {
        self.mods
            .iter()
            .fold(0u64, |e, m| e.wrapping_add(m.epoch()))
    }

    pub fn generation(&self) -> u64 {
        self.mods
            .iter()
            .fold(0u64, |e, m| e.wrapping_add(m.generation()))
    }

    pub fn take_notices(&mut self) -> Vec<String> {
        self.mods
            .iter_mut()
            .filter_map(|m| m.take_notice())
            .collect()
    }

    pub fn get<M: Module + 'static>(&self, id: &str) -> Option<&M> {
        self.mods
            .iter()
            .find(|m| m.id() == id)
            .and_then(|m| m.as_any()?.downcast_ref::<M>())
    }

    pub fn get_mut<M: Module + 'static>(&mut self, id: &str) -> Option<&mut M> {
        self.mods
            .iter_mut()
            .find(|m| m.id() == id)
            .and_then(|m| m.as_any_mut()?.downcast_mut::<M>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) {}
    }

    #[derive(Default)]
    struct Calls([AtomicUsize; 5]);
    impl Calls {
        fn get(&self) -> [usize; 5] {
            std::array::from_fn(|i| self.0[i].load(Relaxed))
        }
    }
    struct Fake(&'static str, Arc<Calls>);
    impl Module for Fake {
        fn id(&self) -> &'static str {
            self.0
        }
        fn start(&mut self, _: &mut ModuleCx) {
            self.1.0[0].fetch_add(1, Relaxed);
        }
        fn on_doc_changed(&mut self, _: &Path, _: u64) {
            self.1.0[1].fetch_add(1, Relaxed);
        }
        fn on_fs_event(&mut self, _: &[FsEvent]) {
            self.1.0[2].fetch_add(1, Relaxed);
        }
        fn on_command(&mut self, id: &str, _: &Path, _: &str, _: &mut ModuleCx) {
            if id == "fake.go" {
                self.1.0[3].fetch_add(1, Relaxed);
            }
        }
        fn poll(&mut self) -> bool {
            self.1.0[4].fetch_add(1, Relaxed) == 0
        }
    }
    fn fake(id: &'static str) -> (Box<dyn Module>, Arc<Calls>) {
        let c = Arc::new(Calls::default());
        (Box::new(Fake(id, c.clone())), c)
    }
    const A: &str = "a.md";
    fn doc(v: u64) -> Option<(&'static Path, u64)> {
        Some((Path::new(A), v))
    }

    #[test]
    fn decoration_skip_ranges_come_from_highlighter_tokens() {
        let spans = [
            (3u32, Tok::Text),
            (4, Tok::Code),
            (2, Tok::LinkUrl),
            (5, Tok::Text),
            (1, Tok::Math),
        ];
        let mut out = Vec::new();
        skip_ranges(&spans, 10, 10, 25, &mut out);
        assert_eq!(out, [3..9, 14..15]);
        skip_ranges(&spans, 10, 15, 20, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0], 0..4);
    }

    #[test]
    fn decorations_are_collected_from_enabled_modules_and_epochs_add_up() {
        struct Deco1(&'static str, u64);
        impl Module for Deco1 {
            fn id(&self) -> &'static str {
                self.0
            }
            fn decorate(
                &self,
                _: &Path,
                text: &str,
                _: &[Range<usize>],
                out: &mut Vec<Deco>,
            ) -> bool {
                out.push(Deco::new(0..text.len(), DecoStyle::Squiggle));
                true
            }
            fn epoch(&self) -> u64 {
                self.1
            }
        }
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut r = Registry::default();
        let mut out = Vec::new();
        assert!(
            !r.decorate_all(Path::new(A), "ab", &[], &|| false, &mut out)
                && out.is_empty()
                && r.epoch() == 0,
            "no module: nothing, no cost"
        );
        r.enable(Box::new(Deco1("d1", 2)), &mut cx);
        r.enable(Box::new(Deco1("d2", 5)), &mut cx);
        assert!(
            r.decorate_all(Path::new(A), "ab", &[], &|| false, &mut out)
                && out.len() == 2
                && r.epoch() == 7
        );
        r.disable("d1");
        assert_eq!(r.epoch(), 5);
    }

    #[test]
    fn empty_registry_calls_nothing() {
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut r = Registry::default();
        assert!(!r.any() && !r.frame(doc(1)));
        r.on_fs_event(&[FsEvent::Rescan]);
        r.on_command("fake.go", Path::new(""), "", &mut cx);
        r.go_live(&mut cx);
        let (m, c) = fake("fake");
        r.enable(m, &mut cx);
        r.disable("fake");
        assert!(!r.frame(doc(2)));
        assert_eq!(c.get(), [1, 0, 0, 0, 0]);
    }

    #[test]
    fn hooks_reach_enabled_modules_and_start_after_go_live() {
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut r = Registry::default();
        let (m, c) = fake("fake");
        r.enable(m, &mut cx);
        assert!(r.enabled("fake") && c.get()[0] == 0);
        r.go_live(&mut cx);
        assert_eq!(c.get()[0], 1);
        assert!(r.frame(doc(1)));
        assert!(!r.frame(doc(1)));
        assert!(!r.frame(doc(2)));
        assert_eq!((c.get()[1], c.get()[4]), (2, 3));
        r.on_fs_event(&[FsEvent::Rescan]);
        r.on_command("fake.go", Path::new(""), "", &mut cx);
        r.on_command("other", Path::new(""), "", &mut cx);
        assert_eq!((c.get()[2], c.get()[3]), (1, 1));
        r.disable("fake");
        assert!(!r.any());
    }

    #[test]
    fn go_live_does_not_resend_roots() {
        struct Roots(Arc<AtomicUsize>);
        impl Module for Roots {
            fn id(&self) -> &'static str {
                "roots"
            }
            fn on_workspace_roots(&mut self, _: &[PathBuf]) {
                self.0.fetch_add(1, Relaxed);
            }
        }
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut r = Registry::default();
        let n = Arc::new(AtomicUsize::new(0));
        r.set_roots(&[PathBuf::from("/r")]);
        r.enable(Box::new(Roots(n.clone())), &mut cx);
        r.go_live(&mut cx);
        assert_eq!(n.load(Relaxed), 1);
    }

    #[test]
    fn a_module_enabled_later_sees_the_current_document() {
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut r = Registry::default();
        let (m1, c1) = fake("one");
        let (m2, c2) = fake("two");
        r.enable(m1, &mut cx);
        r.frame(doc(1));
        r.enable(m2, &mut cx);
        r.frame(doc(1));
        assert_eq!((c1.get()[1], c2.get()[1]), (2, 1));
    }

    #[cfg(all(
        feature = "kanban",
        feature = "codehl",
        feature = "git",
        feature = "calendar"
    ))]
    #[test]
    fn sync_follows_the_config_and_kanban_defaults_on() {
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut r = Registry::default();
        let (old, note) = AppConfig::from_json(b"{}", "test");
        assert!(
            note.is_none() && old.module_kanban,
            "old config files get the default"
        );
        let mut cfg = AppConfig {
            module_kanban: false,
            module_codehl: false,
            module_ligatures: false,
            module_git: false,
            module_calendar: false,
            module_plugins: false,
            ..Default::default()
        };
        assert!(!r.sync(DEFS, &cfg, &mut cx) && !r.any());
        cfg.module_kanban = true;
        assert!(r.sync(DEFS, &cfg, &mut cx) && r.enabled(KANBAN) && !r.enabled(CODEHL));
        assert!(!r.sync(DEFS, &cfg, &mut cx));
        cfg.module_codehl = true;
        assert!(r.sync(DEFS, &cfg, &mut cx) && r.enabled(CODEHL));
        cfg.module_ligatures = true;
        assert!(r.sync(DEFS, &cfg, &mut cx) && r.enabled(LIGATURES));
        cfg.module_git = true;
        assert!(r.sync(DEFS, &cfg, &mut cx) && r.enabled(GIT));
        cfg.module_calendar = true;
        assert!(r.sync(DEFS, &cfg, &mut cx) && r.enabled(CALENDAR));
        cfg.module_kanban = false;
        cfg.module_codehl = false;
        cfg.module_ligatures = false;
        cfg.module_git = false;
        cfg.module_calendar = false;
        assert!(r.sync(DEFS, &cfg, &mut cx) && !r.any());
    }
}
