use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

pub const MAX_MSG: usize = 1 << 20;
pub const MAX_NOTE: usize = 4 << 20;
pub const MAX_DECOS: usize = 10_000;
pub const MAX_ROWS: usize = 5_000;
pub const MAX_TOAST: usize = 200;
pub const MAX_TITLE: usize = 100;
pub const MAX_ROW_TEXT: usize = 500;
pub const MAX_EDITS: usize = 1_000;
pub const MAX_CELLS: usize = 4_096;
pub const MAX_COLS: usize = 64;
pub const MAX_CELL_TEXT: usize = 8;
pub const MAX_STATE: usize = 64 << 10;
pub const MAX_BOOT_MS: u32 = 10_000;
pub const MAX_SETTINGS: usize = 64;

pub type Span = [usize; 2];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Start {
        roots: Vec<PathBuf>,
        api: u32,
    },
    Command {
        cmd: String,
        arg: String,
        active: Option<Active>,
    },
    Save {
        path: PathBuf,
    },
    DocChanged {
        path: PathBuf,
        version: u64,
    },
    IndexChanged {
        generation: u64,
    },
    Decorate {
        items: Vec<DecoItem>,
    },
    PanelRow {
        row: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        pane: Option<String>,
    },
    PanelCell {
        cell: usize,
        pane: String,
    },
    PaneOpen {
        pane: String,
        active: Option<Active>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Active {
    pub path: PathBuf,
    pub version: u64,
    pub sel: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecoItem {
    pub key: u64,
    pub text: String,
    pub skip: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostReq {
    ReadNote {
        path: String,
        #[serde(default)]
        live: bool,
    },
    ListNotes { under: Option<String> },
    Links { path: String },
    Backlinks { path: String },
    Log { text: String },
    LoadState,
    SaveState { data: String },
}

impl HostReq {
    pub fn answer_cap(&self) -> usize {
        match self {
            Self::ReadNote { .. } => MAX_NOTE,
            _ => MAX_MSG,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Answer {
    Text(String),
    Notes(Vec<NoteEntry>),
    Paths(Vec<PathBuf>),
    Live { text: String, version: Option<u64> },
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteEntry {
    pub path: PathBuf,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostError {
    BadRequest = -1,
    Denied = -2,
    Unavailable = -3,
    NotFound = -4,
    TooLarge = -5,
}

impl HostError {
    pub fn code(self) -> i32 {
        self as i32
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Reply {
    pub decorations: Vec<Decorations>,
    pub edits: Vec<Edit>,
    pub insert: Option<String>,
    pub create: Option<Create>,
    pub open: Option<Open>,
    pub toast: Option<String>,
    pub panel: Option<Panel>,
    pub pane: Option<PaneReply>,
    pub invalidate_decorations: bool,
    pub effects: Option<EffectsPatch>,
    pub settings: Option<Vec<PluginSetting>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PluginSetting {
    pub group: String,
    pub label: String,
    pub cmd: String,
    pub checked: Option<bool>,
    pub value: Option<String>,
    pub button: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct EffectsPatch {
    pub focus_spotlight: Option<FocusSpotlightSpec>,
    pub crt_boot: Option<CrtBootSpec>,
    pub crt_screen: Option<CrtScreenSpec>,
    pub code_blocks: Option<CodeBlockFxSpec>,
    pub color_glow: Option<ColorGlowSpec>,
}

fn default_true() -> bool {
    true
}

fn default_col_w() -> f32 {
    680.0
}

fn default_boot_ms() -> u32 {
    1400
}

fn default_code_style() -> String {
    "holo".to_string()
}

fn default_one() -> f32 {
    1.0
}

fn default_half() -> f32 {
    0.5
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct FocusSpotlightSpec {
    pub enabled: bool,
    #[serde(default = "default_col_w")]
    pub column_width: f32,
    pub font: Option<String>,
    pub ligatures: Option<bool>,
    pub tint: Option<String>,
    #[serde(default = "default_true")]
    pub sparkles: bool,
    pub exit_cmd: Option<String>,
    #[serde(default = "default_true")]
    pub hide_chrome: bool,
    #[serde(default = "default_half")]
    pub center_height: f32,
}

impl Default for FocusSpotlightSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            column_width: default_col_w(),
            font: None,
            ligatures: None,
            tint: None,
            sparkles: true,
            exit_cmd: None,
            hide_chrome: true,
            center_height: default_half(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CrtBootSpec {
    pub trigger_seq: u64,
    #[serde(default = "default_boot_ms")]
    pub duration_ms: u32,
    pub tint: Option<String>,
}

impl Default for CrtBootSpec {
    fn default() -> Self {
        Self {
            trigger_seq: 0,
            duration_ms: default_boot_ms(),
            tint: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct CrtScreenSpec {
    pub enabled: bool,
    pub scanlines: f32,
    pub vignette: f32,
    pub curvature: f32,
    pub flicker: f32,
    pub chromatic: f32,
    pub tint: Option<String>,
}

impl Default for CrtScreenSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            scanlines: 0.35,
            vignette: 0.35,
            curvature: 0.25,
            flicker: 0.15,
            chromatic: 0.20,
            tint: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CodeBlockFxSpec {
    pub enabled: bool,
    #[serde(default = "default_code_style")]
    pub style: String,
    pub flicker: bool,
    #[serde(default = "default_true")]
    pub hover_scan: bool,
    #[serde(default = "default_true")]
    pub border_glow: bool,
    #[serde(default = "default_true")]
    pub lang_badge: bool,
    #[serde(default = "default_true")]
    pub copy_button: bool,
}

impl Default for CodeBlockFxSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            style: default_code_style(),
            flicker: true,
            hover_scan: true,
            border_glow: true,
            lang_badge: true,
            copy_button: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct ColorGlowSpec {
    pub enabled: bool,
    #[serde(default = "default_one")]
    pub intensity: f32,
    pub include_ui: bool,
}

impl Default for ColorGlowSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            intensity: 1.0,
            include_ui: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct GalaxyPaneSpec {
    pub solar_systems: bool,
    #[serde(default = "default_one")]
    pub glow: f32,
    #[serde(default = "default_true")]
    pub show_labels: bool,
    pub paused: bool,
    pub filter: String,
    pub solar_toggle_cmd: Option<String>,
}

impl Default for GalaxyPaneSpec {
    fn default() -> Self {
        Self {
            solar_systems: false,
            glow: 1.0,
            show_labels: true,
            paused: false,
            filter: String::new(),
            solar_toggle_cmd: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PaneReply {
    pub id: String,
    #[serde(flatten)]
    pub panel: Panel,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Decorations {
    pub key: u64,
    pub decos: Vec<DecoSpan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct DecoSpan {
    pub range: Span,
    pub style: Style,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Squiggle,
    Underline,
    Highlight,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Edit {
    pub path: String,
    pub version: u64,
    pub range: Span,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Create {
    pub dir: String,
    pub name: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Open {
    pub path: String,
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Panel {
    pub title: String,
    #[serde(default)]
    pub rows: Vec<Row>,
    #[serde(default)]
    pub cols: usize,
    #[serde(default)]
    pub cells: Vec<Cell>,
    #[serde(default)]
    pub galaxy: Option<GalaxyPaneSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Cell {
    #[serde(default)]
    pub text: String,
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub mark: Option<Mark>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Dot,
    Ring,
    Frame,
}

pub fn color(s: &str) -> Option<[u8; 3]> {
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6)?;
    let at = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

impl Panel {
    fn check(&self, pane: bool) -> Result<(), String> {
        if self.rows.len() > MAX_ROWS {
            return Err(format!(
                "panel has {} rows, the limit is {MAX_ROWS}",
                self.rows.len()
            ));
        }
        if self.title.chars().count() > MAX_TITLE {
            return Err(format!("panel title is over {MAX_TITLE} characters"));
        }
        if self.rows.iter().any(|r| r.text.chars().count() > MAX_ROW_TEXT) {
            return Err(format!("a panel row is over {MAX_ROW_TEXT} characters"));
        }
        if let Some(g) = &self.galaxy {
            if !pane {
                return Err("galaxy view is shown only in a pane".to_string());
            }
            if !g.glow.is_finite() || !(0.0..=2.0).contains(&g.glow) {
                return Err("galaxy glow must be between 0.0 and 2.0".to_string());
            }
            if g.filter.chars().count() > MAX_TITLE {
                return Err(format!("galaxy filter is over {MAX_TITLE} characters"));
            }
        }
        if self.cells.is_empty() && self.cols == 0 {
            return Ok(());
        }
        if !pane {
            return Err("grid cells are shown only in a pane".to_string());
        }
        if !(1..=MAX_COLS).contains(&self.cols) {
            return Err(format!("grid cols must be 1 to {MAX_COLS}"));
        }
        if self.cells.len() > MAX_CELLS {
            return Err(format!(
                "grid has {} cells, the limit is {MAX_CELLS}",
                self.cells.len()
            ));
        }
        for c in &self.cells {
            if c.text.chars().count() > MAX_CELL_TEXT {
                return Err(format!("a grid cell is over {MAX_CELL_TEXT} characters"));
            }
            if let Some(bad) = [&c.fg, &c.bg]
                .into_iter()
                .flatten()
                .find(|s| color(s).is_none())
            {
                return Err(format!("colour {bad:?} is not #rrggbb"));
            }
        }
        Ok(())
    }
}

fn check_opt_color(tint: Option<&str>, what: &str) -> Result<(), String> {
    if let Some(s) = tint
        && color(s).is_none()
    {
        return Err(format!("{what} tint {s:?} is not #rrggbb"));
    }
    Ok(())
}

fn check_unit(v: f32, what: &str) -> Result<(), String> {
    if !v.is_finite() || !(0.0..=1.0).contains(&v) {
        return Err(format!("{what} must be between 0.0 and 1.0"));
    }
    Ok(())
}

impl EffectsPatch {
    pub fn check(&self) -> Result<(), String> {
        if let Some(s) = &self.focus_spotlight {
            if !s.column_width.is_finite() || !(200.0..=2000.0).contains(&s.column_width) {
                return Err("spotlight column_width must be between 200 and 2000".to_string());
            }
            if let Some(f) = s.font.as_deref()
                && !matches!(f, "default" | "typewriter")
            {
                return Err(format!("spotlight font {f:?} is unsupported"));
            }
            check_opt_color(s.tint.as_deref(), "spotlight")?;
        }
        if let Some(b) = &self.crt_boot {
            if b.duration_ms > MAX_BOOT_MS {
                return Err(format!("crt_boot duration_ms exceeds {MAX_BOOT_MS}"));
            }
            check_opt_color(b.tint.as_deref(), "crt_boot")?;
        }
        if let Some(c) = &self.crt_screen {
            check_unit(c.scanlines, "crt_screen scanlines")?;
            check_unit(c.vignette, "crt_screen vignette")?;
            check_unit(c.curvature, "crt_screen curvature")?;
            check_unit(c.flicker, "crt_screen flicker")?;
            check_unit(c.chromatic, "crt_screen chromatic")?;
            check_opt_color(c.tint.as_deref(), "crt_screen")?;
        }
        if let Some(cb) = &self.code_blocks
            && !matches!(cb.style.as_str(), "holo" | "ember" | "cyberpunk" | "theme")
        {
            return Err(format!("code_blocks style {:?} is unsupported", cb.style));
        }
        if let Some(g) = &self.color_glow
            && (!g.intensity.is_finite() || !(0.0..=2.0).contains(&g.intensity))
        {
            return Err("color_glow intensity must be between 0.0 and 2.0".to_string());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Row {
    pub text: String,
    pub path: Option<String>,
    pub cmd: Option<String>,
}

pub fn decode_reply(bytes: &[u8], event: &Event) -> Result<Reply, String> {
    if bytes.len() > MAX_MSG {
        return Err(format!(
            "reply of {} bytes is over the 1 MB limit",
            bytes.len()
        ));
    }
    let reply: Reply = serde_json::from_slice(bytes).map_err(|e| format!("bad reply: {e}"))?;
    reply.check(event)?;
    Ok(reply)
}

pub fn decode_req(bytes: &[u8]) -> Result<HostReq, HostError> {
    if bytes.len() > MAX_MSG {
        return Err(HostError::TooLarge);
    }
    serde_json::from_slice(bytes).map_err(|_| HostError::BadRequest)
}

impl Reply {
    pub fn check(&self, event: &Event) -> Result<(), String> {
        if let Some(t) = &self.toast {
            if t.chars().count() > MAX_TOAST {
                return Err(format!("toast is over {MAX_TOAST} characters"));
            }
        }
        if let Some(p) = &self.panel {
            p.check(false)?;
        }
        if let Some(p) = &self.pane {
            p.panel.check(true)?;
        }
        if let Some(fx) = &self.effects {
            fx.check()?;
        }
        if self.edits.len() > MAX_EDITS {
            return Err(format!(
                "{} edits, the limit is {MAX_EDITS}",
                self.edits.len()
            ));
        }
        if let Some(e) = self.edits.iter().find(|e| e.range[0] > e.range[1]) {
            return Err(format!(
                "edit range {}..{} is reversed",
                e.range[0], e.range[1]
            ));
        }
        let items: &[DecoItem] = match event {
            Event::Decorate { items } => items,
            _ => &[],
        };
        if self.decorations.len() > items.len() {
            return Err("decorations for paragraphs that were not asked for".to_string());
        }
        let total: usize = self.decorations.iter().map(|d| d.decos.len()).sum();
        if total > MAX_DECOS {
            return Err(format!("{total} decorations, the limit is {MAX_DECOS}"));
        }
        for (i, d) in self.decorations.iter().enumerate() {
            if self.decorations[..i].iter().any(|e| e.key == d.key) {
                return Err(format!("decorations for key {} twice", d.key));
            }
            let item = items
                .iter()
                .find(|i| i.key == d.key)
                .ok_or_else(|| format!("decorations for unknown key {}", d.key))?;
            check_spans(&item.text, d.decos.iter().map(|s| s.range))?;
        }
        Ok(())
    }
}

pub fn check_spans(text: &str, spans: impl IntoIterator<Item = Span>) -> Result<(), String> {
    let mut end = 0;
    for [a, b] in spans {
        if a < end
            || a >= b
            || b > text.len()
            || !text.is_char_boundary(a)
            || !text.is_char_boundary(b)
        {
            return Err(format!(
                "range {a}..{b} is not a sorted, disjoint, non-empty range on char boundaries of a {} byte text",
                text.len()
            ));
        }
        end = b;
    }
    Ok(())
}

pub fn resolve(roots: &[PathBuf], path: &str) -> Option<PathBuf> {
    let p = Path::new(path);
    let dots = |c: Component| match c {
        Component::Normal(n) => n.to_string_lossy().trim_end_matches([' ', '.']).is_empty(),
        _ => false,
    };
    if path.is_empty() || p.components().any(|c| c == Component::ParentDir || dots(c)) {
        return None;
    }
    roots.iter().find_map(|root| {
        let root = std::path::absolute(root).ok()?;
        let full = std::path::absolute(root.join(p)).ok()?;
        full.starts_with(&root).then_some(full)
    })
}

pub fn plain_name(name: &str) -> bool {
    let mut c = Path::new(name).components();
    matches!((c.next(), c.next()), (Some(Component::Normal(n)), None) if n.to_str() == Some(name))
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.ends_with([' ', '.'])
        && !name.chars().any(char::is_control)
        && !reserved(name)
}

fn reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deco_event() -> Event {
        Event::Decorate {
            items: vec![
                DecoItem {
                    key: 1,
                    text: "über alles".into(),
                    skip: vec![],
                },
                DecoItem {
                    key: 2,
                    text: "plain text".into(),
                    skip: vec![[0, 2]],
                },
            ],
        }
    }

    #[test]
    fn event_json_shape() {
        let e = Event::Command {
            cmd: "count".into(),
            arg: String::new(),
            active: Some(Active {
                path: "a.md".into(),
                version: 3,
                sel: [1, 2],
            }),
        };
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"type":"command","cmd":"count","arg":"","active":{"path":"a.md","version":3,"sel":[1,2]}}"#
        );
        assert_eq!(
            serde_json::to_string(&Answer::Text("x".into())).unwrap(),
            r#""x""#
        );
        assert_eq!(serde_json::to_string(&Answer::Done).unwrap(), "null");
    }

    #[test]
    fn reply_decodes_all_fields_and_ignores_unknown() {
        let json = r#"{"future":1,"decorations":[{"key":1,"decos":[{"range":[0,2],"style":"squiggle"},{"range":[2,5],"style":"highlight"}]}],
            "edits":[{"path":"a.md","version":2,"range":[1,1],"text":"x"}],"insert":"i","create":{"dir":"d","name":"n"},
            "open":{"path":"a.md","line":4},"toast":"hi","panel":{"title":"T","rows":[{"text":"r","path":"a.md"},{"text":"c","cmd":"count"}]},
            "invalidate_decorations":true}"#;
        let r = decode_reply(json.as_bytes(), &deco_event()).unwrap();
        assert_eq!(r.decorations[0].decos[1].style, Style::Highlight);
        assert_eq!(r.create.as_ref().unwrap().text, "");
        assert_eq!(r.open.as_ref().unwrap().line, Some(4));
        assert_eq!(
            r.panel.as_ref().unwrap().rows[1].cmd.as_deref(),
            Some("count")
        );
        assert!(r.invalidate_decorations);
        assert_eq!(
            decode_reply(b"{}", &deco_event()).unwrap(),
            Reply::default()
        );
    }

    #[test]
    fn reply_checks() {
        let bad = [
            r#"{"decorations":[{"key":1,"decos":[{"range":[0,1],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[0,11],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[3,3],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[0,4],"style":"squiggle"},{"range":[3,5],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[5,6],"style":"squiggle"},{"range":[0,1],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":9,"decos":[]}]}"#,
            r#"{"decorations":[{"key":1,"decos":[]},{"key":1,"decos":[]},{"key":1,"decos":[]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[0,4],"style":"squiggle"}]},{"key":2,"decos":[{"range":[2,6],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[0,1],"style":"blink"}]}]}"#,
            r#"{"edits":[{"path":"a","version":1,"range":[2,1],"text":""}]}"#,
            r#"{"toast":1}"#,
            "{",
        ];
        for json in bad {
            assert!(
                decode_reply(json.as_bytes(), &deco_event()).is_err(),
                "{json}"
            );
        }
        let ok = r#"{"decorations":[{"key":1,"decos":[{"range":[0,2],"style":"underline"},{"range":[2,6],"style":"squiggle"}]}]}"#;
        assert!(decode_reply(ok.as_bytes(), &deco_event()).is_ok());
        assert!(decode_reply(ok.as_bytes(), &Event::IndexChanged { generation: 1 }).is_err());
    }

    #[test]
    fn caps_are_failures_not_truncation() {
        let ev = Event::PanelRow { row: 0, pane: None };
        let toast = |n: usize| format!(r#"{{"toast":"{}"}}"#, "ä".repeat(n));
        assert!(decode_reply(toast(MAX_TOAST).as_bytes(), &ev).is_ok());
        assert!(decode_reply(toast(MAX_TOAST + 1).as_bytes(), &ev).is_err());
        let rows = |n: usize| {
            let rows = vec![r#"{"text":""}"#; n].join(",");
            format!(r#"{{"panel":{{"title":"t","rows":[{rows}]}}}}"#)
        };
        assert!(decode_reply(rows(MAX_ROWS).as_bytes(), &ev).is_ok());
        assert!(decode_reply(rows(MAX_ROWS + 1).as_bytes(), &ev).is_err());
        let text = "x".repeat(MAX_DECOS + 1);
        let big = Event::Decorate {
            items: vec![DecoItem {
                key: 7,
                text,
                skip: vec![],
            }],
        };
        let decos = |n: usize| {
            let d: Vec<String> = (0..n)
                .map(|i| format!(r#"{{"range":[{i},{}],"style":"squiggle"}}"#, i + 1))
                .collect();
            format!(
                r#"{{"decorations":[{{"key":7,"decos":[{}]}}]}}"#,
                d.join(",")
            )
        };
        assert!(decode_reply(decos(MAX_DECOS).as_bytes(), &big).is_ok());
        assert!(decode_reply(decos(MAX_DECOS + 1).as_bytes(), &big).is_err());
        let panel = |title: usize, row: usize| {
            format!(
                r#"{{"panel":{{"title":"{}","rows":[{{"text":"{}"}}]}}}}"#,
                "ä".repeat(title),
                "ä".repeat(row)
            )
        };
        assert!(decode_reply(panel(MAX_TITLE, MAX_ROW_TEXT).as_bytes(), &ev).is_ok());
        assert!(decode_reply(panel(MAX_TITLE + 1, 1).as_bytes(), &ev).is_err());
        assert!(decode_reply(panel(1, MAX_ROW_TEXT + 1).as_bytes(), &ev).is_err());
        let edits = |n: usize| {
            let e = vec![r#"{"path":"a.md","version":1,"range":[0,0],"text":""}"#; n].join(",");
            format!(r#"{{"edits":[{e}]}}"#)
        };
        assert!(decode_reply(edits(MAX_EDITS).as_bytes(), &ev).is_ok());
        assert!(decode_reply(edits(MAX_EDITS + 1).as_bytes(), &ev).is_err());
        let pad = format!(r#"{{"insert":"{}"}}"#, "x".repeat(MAX_MSG));
        assert!(decode_reply(pad.as_bytes(), &ev).is_err());
    }

    #[test]
    fn pane_grids_are_checked_and_old_event_shapes_stay() {
        let json = |e: &Event| serde_json::to_string(e).unwrap();
        assert_eq!(
            json(&Event::PanelRow { row: 0, pane: None }),
            r#"{"type":"panel_row","row":0}"#
        );
        assert_eq!(
            json(&Event::PanelRow {
                row: 1,
                pane: Some("b".into())
            }),
            r#"{"type":"panel_row","row":1,"pane":"b"}"#
        );
        assert_eq!(
            json(&Event::PanelCell {
                cell: 12,
                pane: "board".into()
            }),
            r#"{"type":"panel_cell","cell":12,"pane":"board"}"#
        );
        assert_eq!(
            json(&Event::PaneOpen {
                pane: "board".into(),
                active: None
            }),
            r#"{"type":"pane_open","pane":"board","active":null}"#
        );
        assert_eq!(
            serde_json::to_string(&Answer::Live {
                text: "x".into(),
                version: Some(3)
            })
            .unwrap(),
            r#"{"text":"x","version":3}"#
        );
        let ev = Event::PanelRow { row: 0, pane: None };
        let grid = |cols: usize, cells: &str| {
            format!(r#"{{"pane":{{"id":"b","title":"t","cols":{cols},"cells":[{cells}],"rows":[{{"text":"New"}}]}}}}"#)
        };
        let ok = grid(
            8,
            r##"{"text":"♞","fg":"#000000","bg":"#B58863","mark":"dot"},{},{"mark":"ring"},{"mark":"frame"}"##,
        );
        let r = decode_reply(ok.as_bytes(), &ev).unwrap();
        let p = r.pane.unwrap();
        assert_eq!((p.id.as_str(), p.panel.cols, p.panel.cells.len()), ("b", 8, 4));
        assert_eq!(p.panel.cells[0].mark, Some(Mark::Dot));
        assert_eq!(color("#B58863"), Some([0xb5, 0x88, 0x63]));
        let many = vec!["{}"; MAX_CELLS].join(",");
        assert!(decode_reply(grid(8, &many).as_bytes(), &ev).is_ok());
        let too_many = vec!["{}"; MAX_CELLS + 1].join(",");
        for bad in [
            grid(0, "{}"),
            grid(MAX_COLS + 1, "{}"),
            grid(8, r##"{"bg":"#zz0000"}"##),
            grid(8, r#"{"fg":"red"}"#),
            grid(8, r##"{"bg":"#fff"}"##),
            grid(8, r#"{"text":"123456789"}"#),
            grid(8, r#"{"mark":"blink"}"#),
            grid(8, &too_many),
            r#"{"panel":{"title":"t","cols":8,"cells":[{}]}}"#.to_string(),
            r#"{"pane":{"title":"t"}}"#.to_string(),
        ] {
            assert!(decode_reply(bad.as_bytes(), &ev).is_err(), "{bad:.80}");
        }
        assert!(
            decode_reply(br#"{"panel":{"title":"no rows"}}"#, &ev).is_ok(),
            "rows may be left out"
        );
    }

    #[test]
    fn host_requests_decode() {
        assert_eq!(
            decode_req(br#"{"type":"list_notes"}"#),
            Ok(HostReq::ListNotes { under: None })
        );
        assert_eq!(
            decode_req(br#"{"type":"read_note","path":"a.md"}"#),
            Ok(HostReq::ReadNote {
                path: "a.md".into(),
                live: false
            })
        );
        assert_eq!(
            decode_req(br#"{"type":"read_note","path":"a.md","live":true}"#),
            Ok(HostReq::ReadNote {
                path: "a.md".into(),
                live: true
            })
        );
        assert_eq!(
            decode_req(br#"{"type":"exec"}"#),
            Err(HostError::BadRequest)
        );
        assert_eq!(
            decode_req(&vec![b' '; MAX_MSG + 1]),
            Err(HostError::TooLarge)
        );
        assert_eq!(
            HostReq::ReadNote {
                path: String::new(),
                live: true
            }
            .answer_cap(),
            MAX_NOTE
        );
    }

    #[test]
    fn paths_stay_inside_roots() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a");
        let b = t.path().join("b");
        let roots = [a.clone(), b.clone()];
        assert_eq!(resolve(&roots, "n.md"), Some(a.join("n.md")));
        assert_eq!(resolve(&roots, "x/./n.md"), Some(a.join("x").join("n.md")));
        let inside_b = b.join("n.md");
        assert_eq!(resolve(&roots, inside_b.to_str().unwrap()), Some(inside_b));
        let outside = t.path().join("c").join("n.md");
        for bad in [
            "",
            "../n.md",
            "x/../../n.md",
            ".. /n.md",
            "x/.../n.md",
            outside.to_str().unwrap(),
        ] {
            assert_eq!(resolve(&roots, bad), None, "{bad}");
        }
        assert_eq!(resolve(&[], "n.md"), None);
    }

    #[test]
    fn path_escapes_never_leave_the_roots() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a");
        let roots = [a.clone()];
        let outside = t.path().join("b").join("n.md");
        let table = [
            "..",
            "../n.md",
            "x/../../n.md",
            "x/..",
            ".. /n.md",
            "../ /n.md",
            "x/.. ./n.md",
            "x/. ./n.md",
            "...",
            "/etc/passwd",
            "/",
            outside.to_str().unwrap(),
            "C:\\Windows\\win.ini",
            "C:n.md",
            "\\\\server\\share\\n.md",
            "\\\\?\\C:\\n.md",
            "\\n.md",
            "x\\..\\..\\n.md",
        ];
        for bad in table {
            let got = resolve(&roots, bad);
            assert!(
                got.as_ref().is_none_or(|p| p.starts_with(&a) && p != &a),
                "{bad}: {got:?}"
            );
        }
        for unix_bad in [
            "..",
            "../n.md",
            "x/..",
            ".. /n.md",
            "...",
            "/etc/passwd",
            "/",
        ] {
            assert_eq!(resolve(&roots, unix_bad), None, "{unix_bad}");
        }
    }

    #[test]
    fn plain_names_are_one_normal_component() {
        for ok in ["n.md", "Idea", ".hidden.md", "ä b.typ"] {
            assert!(plain_name(ok), "{ok}");
        }
        for bad in [
            "", ".", "..", "...", "a/b", "/abs", "a\\b", "C:n.md", "C:\\x", "\\\\s\\x", "n. ",
            "n.", "x/", "./x", "a\0b", "a\nb",
        ] {
            assert!(!plain_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn seeded_decode_loop_never_panics_and_keeps_caps() {
        let mut s: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let event = deco_event();
        let seeds: [&[u8]; 4] = [
            br#"{"decorations":[{"key":1,"decos":[{"range":[0,2],"style":"squiggle"},{"range":[2,6],"style":"underline"}]},{"key":2,"decos":[{"range":[0,5],"style":"highlight"}]}]}"#,
            br#"{"toast":"hello","panel":{"title":"t","rows":[{"text":"a","path":"x.md"},{"text":"b","cmd":"c"}]},"invalidate_decorations":true}"#,
            br#"{"edits":[{"path":"a.md","version":1,"range":[0,3],"text":"xyz"}],"open":{"path":"a.md","line":2}}"#,
            br#"{"type":"read_note","path":"a.md"}"#,
        ];
        let alphabet = b"{}[]:,\"0123456789-eE.abcdefghijklmnopqrstuvwxyz \\\xc3\xbc\xff";
        let mut accepted = 0;
        for i in 0..100_000 {
            let input: Vec<u8> = match i % 3 {
                0 => (0..next() % 200).map(|_| next() as u8).collect(),
                1 => {
                    let seed = seeds[(next() % 4) as usize];
                    seed[..(next() as usize % (seed.len() + 1))].to_vec()
                }
                _ => {
                    let mut v = seeds[(next() % 4) as usize].to_vec();
                    for _ in 0..1 + next() % 4 {
                        let at = next() as usize % v.len();
                        v[at] = alphabet[next() as usize % alphabet.len()];
                    }
                    v
                }
            };
            let _ = decode_req(&input);
            if let Ok(r) = decode_reply(&input, &event) {
                accepted += 1;
                assert!(
                    r.toast
                        .as_ref()
                        .is_none_or(|t| t.chars().count() <= MAX_TOAST)
                );
                assert!(r.panel.as_ref().is_none_or(|p| p.rows.len() <= MAX_ROWS));
                for d in &r.decorations {
                    let Event::Decorate { items } = &event else {
                        unreachable!()
                    };
                    let text = &items.iter().find(|it| it.key == d.key).unwrap().text;
                    for s in &d.decos {
                        assert!(!text[s.range[0]..s.range[1]].is_empty());
                    }
                }
            }
        }
        assert!(accepted > 100, "{accepted}");
    }

    #[test]
    fn visual_effects_and_state_requests_validate_caps_and_ranges() {
        let ev = Event::Start {
            roots: vec![],
            api: 1,
        };
        let ok = br##"{
            "effects": {
                "focus_spotlight": {"enabled": true, "column_width": 680.0, "font": "typewriter", "ligatures": true},
                "crt_boot": {"trigger_seq": 1, "duration_ms": 1400, "tint": "#7300ff"},
                "crt_screen": {"enabled": true, "scanlines": 0.4, "vignette": 0.3, "curvature": 0.2, "flicker": 0.1, "chromatic": 0.2},
                "code_blocks": {"enabled": true, "style": "holo"},
                "color_glow": {"enabled": true, "intensity": 1.2, "include_ui": true}
            },
            "pane": {
                "id": "galaxy",
                "title": "Galaxy",
                "galaxy": {"solar_systems": true, "glow": 1.0, "show_labels": true}
            }
        }"##;
        assert!(decode_reply(ok, &ev).is_ok());

        let bad_panel_galaxy =
            br#"{"panel":{"title":"Sidebar","galaxy":{"solar_systems":false,"glow":1.0}}}"#;
        assert!(decode_reply(bad_panel_galaxy, &ev).is_err());

        let bad_font = br#"{"effects":{"focus_spotlight":{"enabled":true,"font":"comic"}}}"#;
        assert!(decode_reply(bad_font, &ev).is_err());

        let bad_code = br#"{"effects":{"code_blocks":{"enabled":true,"style":"neon"}}}"#;
        assert!(decode_reply(bad_code, &ev).is_err());

        let bad_crt = br#"{"effects":{"crt_screen":{"enabled":true,"scanlines":1.5}}}"#;
        assert!(decode_reply(bad_crt, &ev).is_err());

        assert_eq!(
            decode_req(br#"{"type":"load_state"}"#).unwrap(),
            HostReq::LoadState
        );
        assert_eq!(
            decode_req(br#"{"type":"save_state","data":"{\"ok\":true}"}"#).unwrap(),
            HostReq::SaveState {
                data: "{\"ok\":true}".into()
            }
        );
    }
}
