use crate::command::Command;
use crate::i18n::tr;
use crate::platform::Waker;
use crate::state::AppState;
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term, TermMode, point_to_viewport, viewport_to_point};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use crossbeam_channel::Receiver;
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const UNDERLINE: u8 = 4;
pub const SELECTED: u8 = 8;
pub const STRIKE: u8 = 16;
pub const SPACER: u8 = 32;
pub const WIDE: u8 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cell {
    pub c: char,
    pub fg: [u8; 3],
    pub bg: [u8; 3],
    pub flags: u8,
}

#[derive(Debug, Clone, Default)]
pub struct Screen {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
    pub cursor: Option<(usize, usize)>,
    pub app_cursor: bool,
    pub bracketed_paste: bool,
    pub alt_screen: bool,
    pub mouse: Mouse,
    pub scrolled: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MouseMode {
    #[default]
    Off,
    Clicks,
    Drags,
    Moves,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mouse {
    pub mode: MouseMode,
    pub sgr: bool,
}

impl Mouse {
    pub fn report(self, button: u8, down: bool, row: usize, col: usize) -> Vec<u8> {
        if self.sgr {
            let end = if down { 'M' } else { 'm' };
            return format!("\x1b[<{button};{};{}{end}", col + 1, row + 1).into_bytes();
        }
        if row.max(col) >= 223 {
            return Vec::new();
        }
        let button = if down { button } else { button | 3 };
        let at = |n: usize| (n + 33) as u8;
        vec![0x1b, b'[', b'M', 32 + button, at(col), at(row)]
    }
}

impl Screen {
    pub fn row(&self, r: usize) -> &[Cell] {
        self.cells
            .get(r * self.cols..(r + 1) * self.cols)
            .unwrap_or(&[])
    }

    pub fn text(&self) -> String {
        (0..self.rows)
            .map(|r| {
                self.row(r)
                    .iter()
                    .filter(|c| c.flags & SPACER == 0)
                    .map(|c| c.c)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Running,
    Exited(Option<i32>),
    Failed(String),
}

struct Shared {
    dirty: AtomicBool,
    queue: Mutex<Vec<Msg>>,
    waker: Arc<dyn Waker>,
    exit: Mutex<Option<Option<i32>>>,
    tx: OnceLock<EventLoopSender>,
    look: Mutex<Look>,
    title: Mutex<String>,
    title_wake: Mutex<Option<Instant>>,
}

const TITLE_MAX: usize = 80;
const TITLE_WAKES: Duration = Duration::from_millis(250);

fn clean_title(raw: &str) -> String {
    let hidden = |c: char| matches!(c, '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}');
    let shown = raw.chars().filter(|&c| !c.is_control() && !hidden(c));
    let t: String = shown.take(TITLE_MAX).collect();
    t.trim().to_owned()
}

struct Look {
    fg: [u8; 3],
    bg: [u8; 3],
    size: WindowSize,
}

impl Shared {
    fn wake(&self) {
        if !self.dirty.swap(true, Ordering::AcqRel) {
            self.waker.wake();
        }
    }

    fn set_title(&self, title: String) {
        let old = std::mem::replace(&mut *self.title.lock(), title.clone());
        if old == title {
            return;
        }
        let now = Instant::now();
        let mut last = self.title_wake.lock();
        match last.map(|t| t + TITLE_WAKES) {
            Some(due) if due > now => {
                if last.is_some_and(|t| t <= now) {
                    *last = Some(due);
                    self.waker.wake_after(due - now);
                }
            }
            _ => {
                *last = Some(now);
                self.waker.wake();
            }
        }
    }

    fn keep_title_wake(&self) {
        let now = Instant::now();
        if let Some(due) = self.title_wake.lock().filter(|t| *t > now) {
            self.waker.wake_after(due - now);
        }
    }

    fn send(&self, m: Msg) {
        let mut q = self.queue.lock();
        match self.tx.get() {
            Some(tx) => {
                drop(q);
                let _ = tx.send(m);
            }
            None => q.push(m),
        }
    }

    fn connect(&self, tx: EventLoopSender) {
        let mut q = self.queue.lock();
        for m in q.drain(..) {
            let _ = tx.send(m);
        }
        let _ = self.tx.set(tx);
    }
}

#[derive(Clone)]
pub struct Listener(Arc<Shared>);

impl EventListener for Listener {
    fn send_event(&self, e: Event) {
        let s = &self.0;
        match e {
            Event::Wakeup => s.wake(),
            Event::ChildExit(status) => {
                *s.exit.lock() = Some(status.code());
                s.wake();
            }
            Event::Exit => {
                s.exit.lock().get_or_insert(None);
                s.wake();
            }
            Event::Title(t) => s.set_title(clean_title(&t)),
            Event::ResetTitle => s.set_title(String::new()),
            Event::PtyWrite(text) => s.send(Msg::Input(text.into_bytes().into())),
            Event::ColorRequest(i, answer) => {
                let look = s.look.lock();
                let [r, g, b] = match i {
                    0..256 => palette(i),
                    _ if i == NamedColor::Background as usize => look.bg,
                    _ => look.fg,
                };
                drop(look);
                s.send(Msg::Input(answer(Rgb { r, g, b }).into_bytes().into()));
            }
            Event::TextAreaSizeRequest(answer) => {
                let size = s.look.lock().size;
                s.send(Msg::Input(answer(size).into_bytes().into()));
            }
            _ => {}
        }
    }
}

type Started = (Option<u32>, Option<std::fs::File>);

pub struct Session {
    term: Arc<FairMutex<Term<Listener>>>,
    shared: Arc<Shared>,
    started: Option<Receiver<Result<Started, String>>>,
    pub phase: Phase,
    pub pid: Option<u32>,
    tty: Option<std::fs::File>,
    size: (usize, usize),
    colors: ([u8; 3], [u8; 3]),
    pub screen: Screen,
    pub pressed: (u8, Option<(usize, usize)>),
}

impl Drop for Session {
    fn drop(&mut self) {
        let out = self.releases();
        #[cfg(unix)]
        if let Some(mut tty) = self.tty.as_ref() {
            let _ = std::io::Write::write(&mut tty, &out);
        }
        #[cfg(not(unix))]
        self.send_mouse(out);
        self.shared.send(Msg::Shutdown);
    }
}

pub struct Spawn {
    pub cwd: PathBuf,
    pub program: Option<String>,
    pub args: Vec<String>,
    pub cols: usize,
    pub rows: usize,
    pub cell: (u16, u16),
}

fn window_size(cols: usize, rows: usize, cell: (u16, u16)) -> WindowSize {
    WindowSize {
        num_lines: rows.clamp(1, u16::MAX as usize) as u16,
        num_cols: cols.clamp(1, u16::MAX as usize) as u16,
        cell_width: cell.0.max(1),
        cell_height: cell.1.max(1),
    }
}

impl Session {
    pub fn spawn(sp: Spawn, waker: Arc<dyn Waker>) -> Session {
        let (cols, rows) = (sp.cols.max(2), sp.rows.max(1));
        let ws = window_size(cols, rows, sp.cell);
        let shared = Arc::new(Shared {
            dirty: AtomicBool::new(true),
            queue: Mutex::new(Vec::new()),
            waker,
            exit: Mutex::new(None),
            tx: OnceLock::new(),
            look: Mutex::new(Look {
                fg: [0xd3; 3],
                bg: [0; 3],
                size: ws,
            }),
            title: Mutex::default(),
            title_wake: Mutex::default(),
        });
        let term = Arc::new(FairMutex::new(Term::new(
            Config::default(),
            &TermSize::new(cols, rows),
            Listener(shared.clone()),
        )));
        let opts = tty::Options {
            shell: sp.program.map(|p| tty::Shell::new(p, sp.args)),
            working_directory: Some(sp.cwd),
            drain_on_exit: true,
            env: [
                ("TERM", "xterm-256color"),
                ("COLORTERM", "truecolor"),
                ("TERM_PROGRAM", "iron-sheets"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
            #[cfg(windows)]
            escape_args: true,
        };
        let (tx, rx) = crossbeam_channel::bounded(1);
        let (t2, s2) = (term.clone(), shared.clone());
        let spawned = std::thread::Builder::new()
            .name("terminal spawn".into())
            .spawn(move || {
                let r = start(&opts, ws, t2, &s2);
                let _ = tx.send(r);
                s2.dirty.store(false, Ordering::Release);
                s2.wake();
            });
        let mut s = Session {
            term,
            shared,
            started: Some(rx),
            phase: Phase::Starting,
            pid: None,
            tty: None,
            size: (cols, rows),
            colors: ([0; 3], [0; 3]),
            screen: Screen::default(),
            pressed: (0, None),
        };
        if let Err(e) = spawned {
            s.started = None;
            s.phase = Phase::Failed(e.to_string());
        }
        s
    }

    pub fn title(&self) -> Option<String> {
        Some(self.shared.title.lock().clone()).filter(|t| !t.is_empty())
    }

    pub fn update(&mut self) {
        if let Some(rx) = &self.started {
            match rx.try_recv() {
                Ok(Ok((pid, tty))) => {
                    self.pid = pid;
                    self.tty = tty;
                    self.started = None;
                    self.phase = Phase::Running;
                }
                Ok(Err(e)) => {
                    self.phase = Phase::Failed(e);
                    self.started = None;
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    self.phase = Phase::Failed(tr("The shell did not start").into());
                    self.started = None;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {}
            }
        }
        if matches!(self.phase, Phase::Failed(_) | Phase::Exited(_)) {
            return;
        }
        if let Some(code) = *self.shared.exit.lock() {
            self.phase = Phase::Exited(code);
        }
    }

    pub fn refresh(&mut self, fg: [u8; 3], bg: [u8; 3]) -> bool {
        let dirty = self.shared.dirty.swap(false, Ordering::AcqRel);
        if !dirty && self.colors == (fg, bg) && !self.screen.cells.is_empty() {
            return false;
        }
        if self.colors != (fg, bg) {
            self.colors = (fg, bg);
            let mut look = self.shared.look.lock();
            (look.fg, look.bg) = (fg, bg);
        }
        let term = self.term.lock();
        snapshot(&term, fg, bg, &mut self.screen);
        true
    }

    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return;
        }
        {
            let mut t = self.term.lock();
            if t.grid().display_offset() != 0 {
                t.scroll_display(Scroll::Bottom);
                self.shared.wake();
            }
            if t.selection.take().is_some() {
                self.shared.wake();
            }
        }
        self.shared.send(Msg::Input(bytes));
    }

    pub fn send_mouse(&self, report: Vec<u8>) {
        if !report.is_empty() {
            self.shared.send(Msg::Input(report.into()));
        }
    }

    pub fn release_buttons(&mut self) {
        let out = self.releases();
        self.send_mouse(out);
    }

    fn releases(&mut self) -> Vec<u8> {
        let (held, last) = std::mem::take(&mut self.pressed);
        if held == 0 || self.phase != Phase::Running || self.screen.mouse.mode == MouseMode::Off {
            return Vec::new();
        }
        let (r, c) = last.unwrap_or_default();
        (0..3)
            .filter(|b| held & 1 << b != 0)
            .flat_map(|b| self.screen.mouse.report(b, false, r, c))
            .collect()
    }

    pub fn paste(&self, text: &str) {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if self.screen.bracketed_paste {
            let clean = text.replace('\x1b', "");
            self.write(format!("\x1b[200~{clean}\x1b[201~").into_bytes());
        } else {
            self.write(text.into_bytes());
        }
    }

    pub fn resize(&mut self, cols: usize, rows: usize, cell: (u16, u16)) {
        let (cols, rows) = (cols.max(2), rows.max(1));
        if self.size == (cols, rows) {
            return;
        }
        self.size = (cols, rows);
        self.term.lock().resize(TermSize::new(cols, rows));
        let ws = window_size(cols, rows, cell);
        self.shared.look.lock().size = ws;
        self.shared.send(Msg::Resize(ws));
        self.shared.wake();
    }

    pub fn scroll(&mut self, lines: i32) {
        if lines != 0 {
            self.term.lock().scroll_display(Scroll::Delta(lines));
            self.shared.wake();
        }
    }

    fn point(&self, term: &Term<Listener>, row: usize, col: usize) -> Point {
        let row = row.min(self.size.1.saturating_sub(1));
        let col = col.min(self.size.0.saturating_sub(1));
        viewport_to_point(term.grid().display_offset(), Point::new(row, Column(col)))
    }

    pub fn select_start(&mut self, row: usize, col: usize, right_half: bool, word: bool) {
        let mut t = self.term.lock();
        let p = self.point(&t, row, col);
        let ty = if word {
            SelectionType::Semantic
        } else {
            SelectionType::Simple
        };
        t.selection = Some(Selection::new(ty, p, side(right_half)));
        drop(t);
        self.shared.wake();
    }

    pub fn select_to(&mut self, row: usize, col: usize, right_half: bool) {
        let mut t = self.term.lock();
        let p = self.point(&t, row, col);
        if let Some(s) = t.selection.as_mut() {
            s.update(p, side(right_half));
        }
        drop(t);
        self.shared.wake();
    }

    pub fn clear_selection(&mut self) {
        if self.term.lock().selection.take().is_some() {
            self.shared.wake();
        }
    }

    #[cfg(unix)]
    pub fn busy(&self) -> bool {
        use std::os::fd::AsRawFd;
        let (Some(tty), Some(pid), Phase::Running) = (&self.tty, self.pid, &self.phase) else {
            return false;
        };
        // SAFETY: tcgetpgrp only reads the foreground process group of the open PTY descriptor `tty` owns.
        let group = unsafe { libc::tcgetpgrp(tty.as_raw_fd()) };
        group > 0 && group.unsigned_abs() != pid
    }

    #[cfg(windows)]
    pub fn busy(&self) -> bool {
        matches!((self.pid, &self.phase), (Some(pid), Phase::Running) if has_child(pid))
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term
            .lock()
            .selection_to_string()
            .filter(|s| !s.is_empty())
    }
}

#[cfg(windows)]
fn has_child(pid: u32) -> bool {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    // SAFETY: the snapshot handle is checked and owned once; `entry` carries its size and outlives both walks.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return false;
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while more != 0 {
            if entry.th32ParentProcessID == pid {
                return true;
            }
            more = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
        false
    }
}

fn side(right_half: bool) -> Side {
    if right_half { Side::Right } else { Side::Left }
}

fn start(
    opts: &tty::Options,
    ws: WindowSize,
    term: Arc<FairMutex<Term<Listener>>>,
    sh: &Arc<Shared>,
) -> Result<Started, String> {
    let pty = tty::new(opts, ws, 0).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let started = (Some(pty.child().id()), pty.file().try_clone().ok());
    #[cfg(windows)]
    let started = (
        pty.child_watcher().pid().map(std::num::NonZeroU32::get),
        None,
    );
    let el =
        EventLoop::new(term, Listener(sh.clone()), pty, true, false).map_err(|e| e.to_string())?;
    sh.connect(el.channel());
    drop(el.spawn());
    Ok(started)
}

fn snapshot(term: &Term<Listener>, fg: [u8; 3], bg: [u8; 3], out: &mut Screen) {
    let (cols, rows) = (term.columns(), term.screen_lines());
    let content = term.renderable_content();
    let off = content.display_offset;
    let blank = Cell {
        c: ' ',
        fg,
        bg,
        flags: 0,
    };
    out.cells.clear();
    out.cells.resize(cols * rows, blank);
    out.cols = cols;
    out.rows = rows;
    out.scrolled = off;
    out.app_cursor = content.mode.contains(TermMode::APP_CURSOR);
    out.bracketed_paste = content.mode.contains(TermMode::BRACKETED_PASTE);
    out.alt_screen = content.mode.contains(TermMode::ALT_SCREEN);
    out.mouse = Mouse {
        mode: if content.mode.contains(TermMode::MOUSE_MOTION) {
            MouseMode::Moves
        } else if content.mode.contains(TermMode::MOUSE_DRAG) {
            MouseMode::Drags
        } else if content.mode.contains(TermMode::MOUSE_REPORT_CLICK) {
            MouseMode::Clicks
        } else {
            MouseMode::Off
        },
        sgr: content.mode.contains(TermMode::SGR_MOUSE),
    };
    let sel = content.selection;
    let colors = content.colors;
    for ind in content.display_iter {
        let Some(p) = point_to_viewport(off, ind.point) else {
            continue;
        };
        if p.line >= rows || p.column.0 >= cols {
            continue;
        }
        let mut c = cell(ind.cell, colors, fg, bg);
        if sel.is_some_and(|s| s.contains(ind.point)) {
            c.flags |= SELECTED;
        }
        out.cells[p.line * cols + p.column.0] = c;
    }
    out.cursor = (content.cursor.shape != CursorShape::Hidden)
        .then(|| point_to_viewport(off, content.cursor.point))
        .flatten()
        .filter(|p| p.line < rows && p.column.0 < cols)
        .map(|p| (p.line, p.column.0));
}

fn cell(
    c: &alacritty_terminal::term::cell::Cell,
    colors: &Colors,
    fg0: [u8; 3],
    bg0: [u8; 3],
) -> Cell {
    let f = c.flags;
    let bold = f.contains(Flags::BOLD);
    let mut fg = color(c.fg, colors, fg0, bg0, bold);
    let mut bg = color(c.bg, colors, fg0, bg0, false);
    if f.contains(Flags::DIM) {
        fg = std::array::from_fn(|i| ((u16::from(fg[i]) * 2 + u16::from(bg[i])) / 3) as u8);
    }
    if f.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    let mut flags = 0;
    for (a, b) in [
        (Flags::BOLD, BOLD),
        (Flags::ITALIC, ITALIC),
        (Flags::ALL_UNDERLINES, UNDERLINE),
        (Flags::STRIKEOUT, STRIKE),
        (Flags::WIDE_CHAR_SPACER, SPACER),
        (Flags::LEADING_WIDE_CHAR_SPACER, SPACER),
        (Flags::WIDE_CHAR, WIDE),
    ] {
        if f.intersects(a) {
            flags |= b;
        }
    }
    Cell {
        c: if f.contains(Flags::HIDDEN) || c.c < ' ' {
            ' '
        } else {
            c.c
        },
        fg,
        bg,
        flags,
    }
}

fn color(c: Color, colors: &Colors, fg: [u8; 3], bg: [u8; 3], bold: bool) -> [u8; 3] {
    let idx = |i: usize| colors[i].map_or_else(|| palette(i), |r| [r.r, r.g, r.b]);
    match c {
        Color::Spec(r) => [r.r, r.g, r.b],
        Color::Indexed(i) if bold && i < 8 => idx(usize::from(i) + 8),
        Color::Indexed(i) => idx(usize::from(i)),
        Color::Named(n) => {
            let i = n as usize;
            match n {
                _ if i < 8 && bold => idx(i + 8),
                _ if i < 16 => idx(i),
                NamedColor::Background => colors[i].map_or(bg, |r| [r.r, r.g, r.b]),
                NamedColor::DimBlack
                | NamedColor::DimRed
                | NamedColor::DimGreen
                | NamedColor::DimYellow
                | NamedColor::DimBlue
                | NamedColor::DimMagenta
                | NamedColor::DimCyan
                | NamedColor::DimWhite => {
                    let base = idx(i - NamedColor::DimBlack as usize);
                    base.map(|v| (u16::from(v) * 2 / 3) as u8)
                }
                _ => colors[i].map_or(fg, |r| [r.r, r.g, r.b]),
            }
        }
    }
}

const ANSI: [[u8; 3]; 16] = [
    [0x1d, 0x1f, 0x21],
    [0xcc, 0x33, 0x33],
    [0x4e, 0x9a, 0x06],
    [0xc4, 0xa0, 0x00],
    [0x34, 0x65, 0xa4],
    [0x75, 0x50, 0x7b],
    [0x06, 0x98, 0x9a],
    [0xd3, 0xd7, 0xcf],
    [0x55, 0x57, 0x53],
    [0xef, 0x29, 0x29],
    [0x8a, 0xe2, 0x34],
    [0xfc, 0xe9, 0x4f],
    [0x72, 0x9f, 0xcf],
    [0xad, 0x7f, 0xa8],
    [0x34, 0xe2, 0xe2],
    [0xee, 0xee, 0xec],
];

pub fn palette(i: usize) -> [u8; 3] {
    match i {
        0..16 => ANSI[i],
        16..232 => {
            let i = i - 16;
            let level = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
            [level(i / 36), level((i / 6) % 6), level(i % 6)]
        }
        232..256 => {
            let v = (8 + (i - 232) * 10) as u8;
            [v, v, v]
        }
        _ => [0x80, 0x80, 0x80],
    }
}

#[derive(Default)]
pub struct Terminals {
    sessions: FxHashMap<u64, Session>,
    pub system_ends: bool,
    quit_told: bool,
}

impl Terminals {
    pub fn get(&self, tab: u64) -> Option<&Session> {
        self.sessions.get(&tab)
    }

    pub fn get_mut(&mut self, tab: u64) -> Option<&mut Session> {
        self.sessions.get_mut(&tab)
    }

    pub fn ensure(&mut self, tab: u64, make: impl FnOnce() -> Session) -> &mut Session {
        self.sessions.entry(tab).or_insert_with(make)
    }

    pub fn release_hidden(&mut self, shown: impl Fn(u64) -> bool) {
        for (id, s) in &mut self.sessions {
            if s.pressed.0 != 0 && !shown(*id) {
                s.release_buttons();
            }
        }
    }

    pub fn restart(&mut self, tab: u64) {
        self.sessions.remove(&tab);
    }
}

pub fn spawn_for<U>(
    st: &AppState<U>,
    tab: u64,
    cols: usize,
    rows: usize,
    cell: (u16, u16),
) -> Session {
    let cwd = st
        .tabs
        .tabs
        .iter()
        .find(|t| t.id == tab)
        .and_then(|t| t.term.clone());
    let cwd = existing_or_home(cwd);
    let program = Some(st.config.terminal_shell.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Session::spawn(
        Spawn {
            cwd,
            program,
            args: Vec::new(),
            cols,
            rows,
            cell,
        },
        st.waker.clone(),
    )
}

fn existing_or_home(dir: Option<PathBuf>) -> PathBuf {
    dir.filter(|d| d.is_dir()).unwrap_or_else(home)
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
}

pub fn start_dir<U>(st: &AppState<U>) -> PathBuf {
    let active = st.tabs.active_tab();
    if let Some(d) = active.and_then(|t| t.term.clone()) {
        return d;
    }
    active
        .filter(|t| !t.is_empty())
        .and_then(|t| st.workspace.root_of(&t.path))
        .or_else(|| (!st.workspace.roots.is_empty()).then_some(0))
        .and_then(|i| st.workspace.roots.get(i).cloned())
        .unwrap_or_else(home)
}

pub fn poll<U>(st: &mut AppState<U>) {
    let tabs = &st.tabs.tabs;
    st.terms
        .sessions
        .retain(|id, _| tabs.iter().any(|t| t.id == *id && t.term.is_some()));
    for s in st.terms.sessions.values_mut() {
        s.update();
        s.shared.keep_title_wake();
    }
}

pub(crate) fn execute<U>(st: &mut AppState<U>, cmd: Command) -> Option<Command> {
    match cmd {
        Command::NewTerminal if !st.config.module_terminal => None,
        Command::NewTerminal => {
            let dir = start_dir(st);
            let i = match st
                .tabs
                .active
                .filter(|&a| st.tabs.active_is_empty() && a < st.tabs.tabs.len())
            {
                Some(a) => a,
                None => st.tabs.push_tab(
                    PathBuf::new(),
                    iron_sheets_core::config::ViewMode::Source,
                    false,
                ),
            };
            st.tabs.tabs[i].term = Some(dir);
            st.tabs.active = Some(i);
            None
        }
        Command::CloseTab(i) => ask_close(st, Some(i), cmd),
        Command::CloseActiveTab => ask_close(st, st.tabs.active, cmd),
        Command::CloseOtherTabs(_)
        | Command::CloseTabsToRight(_)
        | Command::CloseTabs(_)
        | Command::CloseAllTabs => ask_close_many(st, cmd),
        Command::Quit => {
            st.terms.quit_told = std::mem::take(&mut st.terms.system_ends);
            Some(cmd)
        }
        Command::QuitNow
            if !st.terms.quit_told && st.terms.sessions.values().any(Session::busy) =>
        {
            st.terms.quit_told = true;
            st.dialogs.confirm_safe(
                tr("Quit Iron Sheets?"),
                tr("A program is still running in a terminal. Quitting ends it.").into(),
                tr("Quit"),
                vec![Command::QuitNow],
            );
            None
        }
        Command::CloseTerminal(id) => {
            st.terms.restart(id);
            st.tabs
                .tabs
                .iter()
                .position(|t| t.id == id)
                .map(Command::CloseTab)
        }
        other => Some(other),
    }
}

fn ask_close<U>(st: &mut AppState<U>, i: Option<usize>, cmd: Command) -> Option<Command> {
    let Some(t) = i.and_then(|i| st.tabs.tabs.get(i)) else {
        return Some(cmd);
    };
    if t.term.is_none() || !st.terms.get(t.id).is_some_and(Session::busy) {
        return Some(cmd);
    }
    st.dialogs.confirm_safe(
        tr("Close terminal?"),
        tr("A program is still running in this terminal. Closing the tab ends it.").into(),
        tr("Close"),
        vec![Command::CloseTerminal(t.id)],
    );
    None
}

fn ask_close_many<U>(st: &mut AppState<U>, cmd: Command) -> Option<Command> {
    let ids: Vec<u64> = st
        .tabs
        .tabs
        .iter()
        .enumerate()
        .filter(|(j, t)| match &cmd {
            Command::CloseOtherTabs(keep) => j != keep,
            Command::CloseTabsToRight(i) => j > i,
            Command::CloseTabs(ids) => ids.contains(&t.id),
            _ => true,
        })
        .map(|(_, t)| t.id)
        .collect();
    let busy = |id: &&u64| st.terms.get(**id).is_some_and(Session::busy);
    let mut then: Vec<Command> = ids
        .iter()
        .filter(busy)
        .map(|&id| Command::CloseTerminal(id))
        .collect();
    if then.is_empty() {
        return Some(cmd);
    }
    then.push(Command::CloseTabs(ids));
    st.dialogs.confirm_safe(
        tr("Close terminal?"),
        tr("A program is still running in a terminal. Closing these tabs ends it.").into(),
        tr("Close"),
        then,
    );
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_short_plain_text() {
        assert_eq!(
            clean_title("ü ~/bau\u{202E}\x07\n\u{2066}x\u{061C}"),
            "ü ~/baux"
        );
        assert_eq!(clean_title(" \u{200B}\t "), "");
        assert_eq!(clean_title(&"ü".repeat(500)), "ü".repeat(TITLE_MAX));
    }

    #[test]
    fn the_old_mouse_encoding_ends_at_cell_223() {
        let old = Mouse {
            mode: MouseMode::Clicks,
            sgr: false,
        };
        assert_eq!(
            old.report(0, true, 222, 222),
            [0x1b, b'[', b'M', 32, 255, 255]
        );
        assert!(old.report(0, true, 223, 0).is_empty());
        assert!(old.report(0, false, 0, 223).is_empty());
        let sgr = Mouse { sgr: true, ..old };
        assert_eq!(sgr.report(0, true, 0, 223), b"\x1b[<0;224;1M");
    }

    #[test]
    fn a_start_folder_that_is_gone_falls_back_to_home() {
        let tmp = std::env::temp_dir();
        assert_eq!(existing_or_home(Some(tmp.clone())), tmp);
        let gone = tmp.join("iron-sheets-no-such-folder-x7");
        assert_eq!(existing_or_home(Some(gone)), home());
        assert_eq!(existing_or_home(None), home());
    }

    #[test]
    fn palette_cube_and_greys() {
        assert_eq!(palette(16), [0, 0, 0]);
        assert_eq!(palette(231), [255, 255, 255]);
        assert_eq!(palette(196), [255, 0, 0]);
        assert_eq!(palette(232), [8, 8, 8]);
        assert_eq!(palette(255), [238, 238, 238]);
    }

    #[test]
    fn colours_resolve_named_indexed_truecolor_and_bold_bright() {
        let c = Colors::default();
        let (fg, bg) = ([1, 2, 3], [4, 5, 6]);
        assert_eq!(
            color(Color::Named(NamedColor::Foreground), &c, fg, bg, false),
            fg
        );
        assert_eq!(
            color(Color::Named(NamedColor::Background), &c, fg, bg, false),
            bg
        );
        assert_eq!(
            color(Color::Named(NamedColor::Red), &c, fg, bg, true),
            ANSI[9]
        );
        assert_eq!(color(Color::Indexed(196), &c, fg, bg, false), [255, 0, 0]);
        let rgb = alacritty_terminal::vte::ansi::Rgb { r: 9, g: 8, b: 7 };
        assert_eq!(color(Color::Spec(rgb), &c, fg, bg, false), [9, 8, 7]);
    }

    struct Count(std::sync::atomic::AtomicUsize);
    impl Waker for Count {
        fn wake(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn wake_after(&self, d: Duration) {
            assert!(d <= TITLE_WAKES);
            self.0.fetch_add(1000, Ordering::Relaxed);
        }
    }

    #[test]
    fn many_titles_wake_the_ui_now_and_once_later() {
        let n = Arc::new(Count(Default::default()));
        let shared = Arc::new(Shared {
            title: Mutex::default(),
            title_wake: Mutex::default(),
            dirty: AtomicBool::new(false),
            queue: Mutex::new(Vec::new()),
            waker: n.clone(),
            exit: Mutex::new(None),
            tx: OnceLock::new(),
            look: look(),
        });
        let l = Listener(shared.clone());
        for k in 0..500 {
            l.send_event(Event::Title(format!("ü {k}")));
        }
        assert_eq!(*shared.title.lock(), "ü 499");
        assert_eq!(n.0.load(Ordering::Relaxed), 1001);
        shared.keep_title_wake();
        assert_eq!(n.0.load(Ordering::Relaxed), 2001, "a frame in between");
        n.0.store(1001, Ordering::Relaxed);
        l.send_event(Event::Title("ü 499".into()));
        *shared.title_wake.lock() = Some(Instant::now() - TITLE_WAKES);
        assert_eq!(n.0.load(Ordering::Relaxed), 1001, "the same title");
        shared.keep_title_wake();
        assert_eq!(n.0.load(Ordering::Relaxed), 1001, "nothing is due");
        l.send_event(Event::ResetTitle);
        assert_eq!(n.0.load(Ordering::Relaxed), 1002);
    }

    fn look() -> Mutex<Look> {
        Mutex::new(Look {
            fg: [1, 2, 3],
            bg: [4, 5, 6],
            size: window_size(80, 24, (8, 16)),
        })
    }

    #[test]
    fn programs_get_the_colours_and_the_size_they_ask_for() {
        let shared = Arc::new(Shared {
            title: Mutex::default(),
            title_wake: Mutex::default(),
            dirty: AtomicBool::new(false),
            queue: Mutex::new(Vec::new()),
            waker: Arc::new(Count(Default::default())),
            exit: Mutex::new(None),
            tx: OnceLock::new(),
            look: look(),
        });
        let l = Listener(shared.clone());
        for i in [
            NamedColor::Foreground as usize,
            NamedColor::Background as usize,
            9,
        ] {
            l.send_event(Event::ColorRequest(
                i,
                Arc::new(|c| format!("{} {} {}", c.r, c.g, c.b)),
            ));
        }
        l.send_event(Event::TextAreaSizeRequest(Arc::new(|s| {
            format!("{}x{}", s.num_cols, s.num_lines)
        })));
        let sent: Vec<String> = shared
            .queue
            .lock()
            .iter()
            .map(|m| match m {
                Msg::Input(b) => String::from_utf8_lossy(b).into_owned(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(sent, ["1 2 3", "4 5 6", "239 41 41", "80x24"]);
    }

    #[test]
    fn mouse_reports_in_both_encodings() {
        let sgr = Mouse {
            mode: MouseMode::Clicks,
            sgr: true,
        };
        assert_eq!(sgr.report(0, true, 4, 9), b"\x1b[<0;10;5M");
        assert_eq!(sgr.report(2, false, 0, 299), b"\x1b[<2;300;1m");
        let old = Mouse { sgr: false, ..sgr };
        assert_eq!(old.report(0, true, 4, 9), b"\x1b[M \x2a\x25");
        assert_eq!(old.report(0, false, 0, 222), b"\x1b[M#\xff!");
    }

    #[test]
    fn a_burst_of_output_wakes_the_ui_once_until_it_snapshots() {
        let n = Arc::new(Count(Default::default()));
        let shared = Arc::new(Shared {
            title: Mutex::default(),
            title_wake: Mutex::default(),
            dirty: AtomicBool::new(false),
            queue: Mutex::new(Vec::new()),
            waker: n.clone(),
            exit: Mutex::new(None),
            tx: OnceLock::new(),
            look: look(),
        });
        let l = Listener(shared.clone());
        for _ in 0..10_000 {
            l.send_event(Event::Wakeup);
        }
        assert_eq!(n.0.load(Ordering::Relaxed), 1);
        shared.dirty.store(false, Ordering::Release);
        l.send_event(Event::Wakeup);
        assert_eq!(n.0.load(Ordering::Relaxed), 2);
    }
}

#[cfg(all(test, any(unix, windows)))]
mod shell_tests {
    use super::*;

    struct Nop;
    impl Waker for Nop {
        fn wake(&self) {}
    }

    fn run(program: &str, args: &[&str]) -> Session {
        run_in(std::env::temp_dir(), program, args)
    }

    fn run_in(cwd: PathBuf, program: &str, args: &[&str]) -> Session {
        Session::spawn(
            Spawn {
                cwd,
                program: Some(program.into()),
                args: args.iter().map(std::string::ToString::to_string).collect(),
                cols: 40,
                rows: 10,
                cell: (8, 16),
            },
            Arc::new(Nop),
        )
    }

    fn wait(s: &mut Session, done: impl Fn(&Session) -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) {
            s.update();
            s.refresh([200; 3], [0; 3]);
            if done(s) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[cfg(unix)]
    #[test]
    fn closing_a_terminal_releases_the_held_button() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let script = format!(
            "trap '' HUP; stty -echo -icanon; printf '\\033[?1002h\\033[?1006hready'; dd bs=1 count=9 of='{}' 2>/dev/null",
            out.display()
        );
        let mut s = run("sh", &["-c", &script]);
        assert!(wait(&mut s, |s| s.screen.mouse.sgr
            && s.screen.text().contains("ready")));
        s.pressed = (1, Some((2, 4)));
        drop(s);
        let t = Instant::now();
        let read = || std::fs::read(&out).unwrap_or_default();
        while read().len() < 9 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(String::from_utf8_lossy(&read()), "\u{1b}[<0;5;3m");
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_command_output_lands_in_the_grid_and_the_exit_code_is_kept() {
        let mut s = run("sh", &["-c", "echo hi; exit 3"]);
        assert!(
            wait(&mut s, |s| s.phase == Phase::Exited(Some(3))),
            "{:?}",
            s.phase
        );
        s.refresh([200; 3], [0; 3]);
        assert!(
            s.screen.text().lines().any(|l| l == "hi"),
            "{}",
            s.screen.text()
        );
    }

    #[cfg(unix)]
    #[test]
    fn typed_input_reaches_the_shell_and_closing_reaps_it() {
        let mut s = run("sh", &[]);
        assert!(wait(&mut s, |s| !s.screen.text().trim().is_empty()));
        s.write(b"echo $((6*7))\r".as_slice());
        assert!(
            wait(&mut s, |s| s.screen.text().lines().any(|l| l == "42")),
            "{}",
            s.screen.text()
        );
        assert_eq!(s.phase, Phase::Running);
        let pid = s.pid.unwrap_or(0);
        drop(s);
        let proc_dir = PathBuf::from(format!("/proc/{pid}"));
        let t = Instant::now();
        while proc_dir.exists() && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !proc_dir.exists(),
            "shell {pid} still there (zombie or alive)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn input_typed_while_the_shell_starts_is_kept() {
        let mut s = run("sh", &["-c", "read x; echo got$x; sleep 5"]);
        assert_eq!(s.phase, Phase::Starting);
        s.write(b"abc\r".as_slice());
        assert!(
            wait(&mut s, |s| s.screen.text().lines().any(|l| l == "gotabc")),
            "{}",
            s.screen.text()
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_conpty_shell_output_lands_in_the_grid_and_the_exit_code_is_kept() {
        let mut s = run("cmd", &["/c", "echo hi& exit 3"]);
        assert!(
            wait(&mut s, |s| s.phase == Phase::Exited(Some(3))),
            "{:?}",
            s.phase
        );
        s.refresh([200; 3], [0; 3]);
        assert!(
            s.screen.text().lines().any(|l| l.trim_end() == "hi"),
            "{}",
            s.screen.text()
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_conpty_shell_starts_in_a_folder_with_spaces_and_umlauts() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("Grün und blau");
        std::fs::create_dir(&cwd).unwrap();
        let mut s = run_in(cwd, "cmd", &[]);
        assert!(wait(&mut s, |s| s.screen.text().contains('>')));
        s.write(b"for %I in (.) do @echo [%~nxI]\r".as_slice());
        assert!(
            wait(&mut s, |s| s.screen.text().contains("[Grün und blau]")),
            "{}",
            s.screen.text()
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_missing_conpty_shell_is_a_failed_state() {
        let mut s = run("iron-sheets-no-such-shell", &[]);
        assert!(wait(&mut s, |s| matches!(s.phase, Phase::Failed(_))));
    }

    #[test]
    fn a_foreground_program_makes_the_terminal_busy() {
        let (shell, sleep): (_, &[u8]) = if cfg!(windows) {
            ("cmd", b"ping -n 4 127.0.0.1 >nul\r")
        } else {
            ("sh", b"sleep 30\r")
        };
        let mut s = run(shell, &[]);
        assert!(wait(&mut s, |s| s.phase == Phase::Running
            && !s.screen.text().trim().is_empty()));
        assert!(!s.busy());
        s.write(sleep);
        assert!(wait(&mut s, Session::busy));
        if cfg!(unix) {
            s.write(b"\x03".as_slice());
        }
        assert!(wait(&mut s, |s| !s.busy()));
    }

    #[cfg(unix)]
    #[test]
    fn a_missing_shell_is_a_failed_state() {
        let mut s = run("/nonexistent/iron-sheets-shell", &[]);
        assert!(wait(&mut s, |s| matches!(s.phase, Phase::Failed(_))));
    }

    #[cfg(unix)]
    #[test]
    fn selection_copies_the_selected_text() {
        let mut s = run("sh", &["-c", "printf 'hello world'; sleep 5"]);
        assert!(wait(&mut s, |s| s.screen.text().contains("hello world")));
        s.select_start(0, 0, false, false);
        s.select_to(0, 4, true);
        assert_eq!(s.selection_text().as_deref(), Some("hello"));
        s.refresh([200; 3], [0; 3]);
        assert!(s.screen.row(0)[..5].iter().all(|c| c.flags & SELECTED != 0));
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;
    use crate::platform::Platform;

    struct P;
    impl Platform for P {
        fn waker(&self) -> Arc<dyn Waker> {
            Arc::new(crate::test_support::NoopWaker)
        }
        fn clipboard_set(&mut self, _: &str) {}
        fn close_window(&mut self) {}
        fn set_title(&mut self, _: &str) {}
    }

    #[test]
    fn new_terminal_takes_the_blank_tab_and_close_terminal_closes_it() {
        let (_d, mut st) = crate::test_support::state_with(&[("a.md", "x")]);
        let _ = crate::command::execute(&mut st, &mut P, Command::NewTab);
        let _ = crate::command::execute(&mut st, &mut P, Command::NewTerminal);
        let t = st.tabs.active_tab().expect("tab");
        assert!(t.term.as_ref().is_some_and(|d| d.is_dir()));
        let id = t.id;
        let _ = crate::command::execute(&mut st, &mut P, Command::CloseTerminal(id));
        assert!(!st.tabs.tabs.iter().any(|t| t.id == id));
    }
}
