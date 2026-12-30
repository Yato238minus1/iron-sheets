use crate::keymap::{Captured, Keymap};
use crate::keys::{Key, Mods, Shortcut};

macro_rules! key_pairs {
    ($($v:ident),+ $(,)?) => {
        pub fn key_from_egui(k: egui::Key) -> Key {
            match k {
                $(egui::Key::$v => Key::$v,)+
            }
        }

        pub fn key_to_egui(k: Key) -> egui::Key {
            match k {
                $(Key::$v => egui::Key::$v,)+
            }
        }
    };
}

key_pairs!(
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Escape,
    Tab,
    Backspace,
    Enter,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Copy,
    Cut,
    Paste,
    Space,
    Colon,
    Comma,
    Minus,
    Period,
    Plus,
    Equals,
    Semicolon,
    Backslash,
    Slash,
    Pipe,
    Questionmark,
    Exclamationmark,
    OpenBracket,
    CloseBracket,
    OpenCurlyBracket,
    CloseCurlyBracket,
    Backtick,
    Quote,
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
    F25,
    F26,
    F27,
    F28,
    F29,
    F30,
    F31,
    F32,
    F33,
    F34,
    F35,
    BrowserBack,
    BrowserForward,
    BrowserRefresh,
    BrowserSearch,
    BrowserHome,
    BrowserFavorites,
    BrowserStop,
    MediaPlayPause,
    MediaTrackNext,
    MediaTrackPrevious,
    MediaStop,
    AudioVolumeMute,
    AudioVolumeDown,
    AudioVolumeUp,
    LaunchMail,
    LaunchApp1,
    LaunchApp2,
    ShiftLeft,
    ShiftRight,
    ControlLeft,
    ControlRight,
    AltLeft,
    AltRight,
    SuperLeft,
    SuperRight,
    IntlBackslash,
    CapsLock,
    NumLock,
    ScrollLock,
    PrintScreen,
    Pause,
    Menu,
    Fn,
    Eject,
    Help,
    Power,
    Sleep,
    Clear
);

pub fn mods_from_egui(m: &egui::Modifiers) -> Mods {
    Mods {
        alt: m.alt,
        shift: m.shift,
        command: m.command || m.mac_cmd,
        ctrl: m.ctrl,
    }
}

pub fn mods_to_egui(m: Mods) -> egui::Modifiers {
    egui::Modifiers {
        alt: m.alt,
        shift: m.shift,
        command: m.command,
        ctrl: m.ctrl,
        mac_cmd: false,
    }
}

pub fn shortcut_to_egui(s: &Shortcut) -> egui::KeyboardShortcut {
    egui::KeyboardShortcut::new(mods_to_egui(s.mods), key_to_egui(s.key))
}

fn altgr(i: &egui::InputState, m: egui::Modifiers) -> bool {
    !m.alt && i.keys_down.contains(&egui::Key::AltRight)
}

fn press_mods(i: &egui::InputState, m: egui::Modifiers) -> Mods {
    let mut mods = mods_from_egui(&m);
    if altgr(i, m) {
        mods.alt = true;
        mods.ctrl = true;
        mods.command = true;
    }
    mods
}

fn typed_at(events: &[egui::Event], n: usize) -> bool {
    matches!(events.get(n + 1), Some(egui::Event::Text(t)) if !t.is_empty())
}

fn presses(i: &egui::InputState) -> Vec<(usize, Shortcut)> {
    i.events
        .iter()
        .enumerate()
        .filter_map(|(n, e)| {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
            {
                let mods = if typed_at(&i.events, n) {
                    mods_from_egui(modifiers)
                } else {
                    press_mods(i, *modifiers)
                };
                (*key != egui::Key::AltRight || modifiers.alt)
                    .then(|| (n, Shortcut::new(mods, key_from_egui(*key))))
            } else {
                None
            }
        })
        .collect()
}

pub fn dispatch(km: &Keymap, ctx: &egui::Context) -> Vec<usize> {
    dispatch_with(km, ctx, |_| true)
}

pub fn dispatch_with(
    km: &Keymap,
    ctx: &egui::Context,
    keep: impl Fn(&iron_sheets_app_core::keymap::Hit) -> bool,
) -> Vec<usize> {
    ctx.input_mut(|i| {
        if !i
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        {
            return Vec::new();
        }
        let (fired, hits): (Vec<usize>, Vec<_>) = presses(i)
            .into_iter()
            .filter_map(|(n, p)| km.lookup(p.key, p.mods).filter(&keep).map(|h| (n, h)))
            .unzip();
        let mut n = 0;
        i.events.retain(|_| {
            n += 1;
            !fired.contains(&(n - 1))
        });
        if hits
            .iter()
            .any(|h| h.binding.mods.alt && !h.binding.mods.command && !h.binding.mods.ctrl)
        {
            i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
        }
        hits.into_iter().map(|h| h.command).collect()
    })
}

pub fn learn_labels(events: &[egui::Event]) -> bool {
    if events.iter().any(|e| {
        matches!(
            e,
            egui::Event::Ime(_)
                | egui::Event::Key {
                    key: egui::Key::AltRight,
                    ..
                }
        )
    }) {
        return false;
    }
    let mut changed = false;
    for w in events.windows(2) {
        if let [
            egui::Event::Key {
                key,
                physical_key: Some(p),
                pressed: true,
                modifiers,
                ..
            },
            egui::Event::Text(t),
        ] = w
            && key == p
            && modifiers.is_none()
        {
            changed |= crate::keys::learn_key_label(key_from_egui(*p), t);
        }
    }
    changed
}

pub fn layout_labels() -> Vec<(Key, String)> {
    #[cfg(windows)]
    {
        windows_labels()
    }
    #[cfg(not(windows))]
    {
        crate::keys::system_layout()
            .map(|l| crate::keys::layout_labels(&l))
            .unwrap_or_default()
    }
}

#[cfg(windows)]
fn windows_labels() -> Vec<(Key, String)> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW, ToUnicodeEx,
    };
    let mut out = Vec::new();
    for (key, us) in crate::keys::LAYOUT_KEYS {
        let Some(scan) = scan_code(key_to_egui(key)) else {
            continue;
        };
        let state = [0u8; 256];
        let mut buf = [0u16; 8];
        // SAFETY: plain Win32 calls on stack buffers whose lengths are passed along.
        let n = unsafe {
            let hkl = GetKeyboardLayout(0);
            let vk = MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, hkl);
            if vk == 0 {
                continue;
            }
            ToUnicodeEx(
                vk,
                scan,
                state.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as i32,
                4,
                hkl,
            )
        };
        let n = usize::try_from(n.unsigned_abs())
            .unwrap_or(0)
            .min(buf.len());
        let s = String::from_utf16_lossy(&buf[..n]);
        let mut c = s.chars();
        if let (Some(ch), None) = (c.next(), c.next())
            && ch != us
            && !ch.is_control()
            && egui::Key::from_name(&s).is_none()
        {
            out.push((key, crate::keys::label_of(ch)));
        }
    }
    out
}

pub fn typing_presses(events: &mut [egui::Event]) {
    for i in 1..events.len() {
        if !matches!(&events[i], egui::Event::Text(t) if !t.is_empty()) {
            continue;
        }
        if let egui::Event::Key {
            pressed: true,
            modifiers,
            ..
        } = &mut events[i - 1]
            && modifiers.ctrl
            && modifiers.alt
        {
            *modifiers = egui::Modifiers {
                shift: modifiers.shift,
                ..Default::default()
            };
        }
    }
}

#[cfg(windows)]
#[derive(Default)]
pub struct PasteWatch {
    v: bool,
    insert: bool,
    pasted: bool,
}

#[cfg(windows)]
impl PasteWatch {
    pub fn swallowed(&mut self, events: &[egui::Event]) -> bool {
        let mut lost = false;
        for e in events {
            match e {
                egui::Event::Paste(_) | egui::Event::PasteImage(_) => {
                    self.pasted = true;
                }
                egui::Event::Key { key, pressed, .. } => {
                    let seen = match key {
                        egui::Key::V => &mut self.v,
                        egui::Key::Insert => &mut self.insert,
                        _ => continue,
                    };
                    if !pressed {
                        lost |= !*seen && !self.pasted;
                        self.pasted = false;
                    }
                    *seen = *pressed;
                }
                _ => {}
            }
        }
        lost
    }
}

#[cfg(windows)]
pub fn clipboard_has_content() -> bool {
    use windows_sys::Win32::System::DataExchange::IsClipboardFormatAvailable;
    const TEXT_AND_PICTURES: [u32; 3] = [1, 8, 13];
    // SAFETY: takes a number, needs no open clipboard.
    (TEXT_AND_PICTURES.iter()).any(|f| unsafe { IsClipboardFormatAvailable(*f) } != 0)
}

#[cfg(windows)]
pub fn recover_ctrl_alt_text(events: &mut Vec<egui::Event>) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, GetKeyboardState, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW, ToUnicodeEx,
    };
    let mut i = 0;
    while i < events.len() {
        let typed = matches!(events.get(i + 1), Some(egui::Event::Text(_)));
        let pressed = match &events[i] {
            egui::Event::Key {
                physical_key: Some(k),
                pressed: true,
                modifiers,
                ..
            } if modifiers.ctrl && modifiers.alt && !typed => {
                scan_code(*k).map(|s| (s, *modifiers))
            }
            _ => None,
        };
        i += 1;
        let Some((scan, mods)) = pressed else {
            continue;
        };
        let mut live = [0u8; 256];
        let mut buf = [0u16; 8];
        // SAFETY: plain Win32 calls on stack buffers whose lengths are passed along.
        let n = unsafe {
            let hkl = GetKeyboardLayout(0);
            let vk = MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, hkl);
            if vk == 0 {
                continue;
            }
            GetKeyboardState(live.as_mut_ptr());
            let state = press_state(mods, live[0x14] & 1);
            ToUnicodeEx(
                vk,
                scan,
                state.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as i32,
                4,
                hkl,
            )
        };
        let Ok(n) = usize::try_from(n) else { continue };
        let text = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        if !text.is_empty() && !text.chars().any(char::is_control) {
            events.insert(i, egui::Event::Text(text));
            i += 1;
        }
    }
}

#[cfg(any(windows, test))]
fn press_state(mods: egui::Modifiers, caps_toggle: u8) -> [u8; 256] {
    let mut s = [0u8; 256];
    let down = 0x80;
    if mods.ctrl {
        s[0x11] = down;
        s[0xA2] = down;
    }
    if mods.alt {
        s[0x12] = down;
        s[0xA5] = down;
    }
    if mods.shift {
        s[0x10] = down;
        s[0xA0] = down;
    }
    s[0x14] = caps_toggle & 1;
    s
}

#[cfg(windows)]
fn scan_code(k: egui::Key) -> Option<u32> {
    use egui::Key as K;
    const ROW1: [K; 12] = [
        K::Num1,
        K::Num2,
        K::Num3,
        K::Num4,
        K::Num5,
        K::Num6,
        K::Num7,
        K::Num8,
        K::Num9,
        K::Num0,
        K::Minus,
        K::Equals,
    ];
    const ROW2: [K; 12] = [
        K::Q,
        K::W,
        K::E,
        K::R,
        K::T,
        K::Y,
        K::U,
        K::I,
        K::O,
        K::P,
        K::OpenBracket,
        K::CloseBracket,
    ];
    const ROW3: [K; 12] = [
        K::A,
        K::S,
        K::D,
        K::F,
        K::G,
        K::H,
        K::J,
        K::K,
        K::L,
        K::Semicolon,
        K::Quote,
        K::Backtick,
    ];
    const ROW4: [K; 10] = [
        K::Z,
        K::X,
        K::C,
        K::V,
        K::B,
        K::N,
        K::M,
        K::Comma,
        K::Period,
        K::Slash,
    ];
    let at = |row: &[K], base: u32| row.iter().position(|&x| x == k).map(|p| base + p as u32);
    at(&ROW1, 0x02)
        .or_else(|| at(&ROW2, 0x10))
        .or_else(|| at(&ROW3, 0x1E))
        .or_else(|| at(&ROW4, 0x2C))
        .or(match k {
            K::Backslash => Some(0x2B),
            K::IntlBackslash => Some(0x56),
            _ => None,
        })
}

pub fn passes_terminal(sc: &Shortcut) -> bool {
    let ctrl = sc.mods.command || sc.mods.ctrl;
    (ctrl && sc.mods.shift && !matches!(sc.key, Key::C | Key::V))
        || (ctrl && matches!(sc.key, Key::Tab | Key::Semicolon))
}

pub fn editor_pressed(km: &Keymap, input: &mut egui::InputState, id: &str) -> bool {
    km.editor_bindings(id)
        .iter()
        .any(|s| input.consume_shortcut(&shortcut_to_egui(s)))
}

fn capture_id() -> egui::Id {
    egui::Id::unique("shortcut_capture_pending")
}

pub fn capture_pending(ctx: &egui::Context) -> Option<Shortcut> {
    ctx.data(|d| d.get_temp(capture_id()))
}

pub fn reset_capture(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Shortcut>(capture_id()));
}

pub fn capture(ctx: &egui::Context) -> Captured {
    let mut pending = capture_pending(ctx);
    let out = ctx.input_mut(|i| {
        let mut cancelled = false;
        for (n, e) in i.events.iter().enumerate() {
            match e {
                egui::Event::WindowFocused(false) => pending = None,
                egui::Event::Key { key, modifiers, .. }
                    if *key == egui::Key::AltRight && !modifiers.alt => {}
                egui::Event::Key {
                    pressed: true,
                    modifiers,
                    ..
                } if typed_at(&i.events, n)
                    && !(modifiers.alt && !modifiers.ctrl && !modifiers.command) => {}
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match Captured::from_press(Shortcut::new(
                    press_mods(i, *modifiers),
                    key_from_egui(*key),
                )) {
                    Captured::Key(sc) => pending = Some(sc),
                    _ => cancelled = true,
                },
                _ => {}
            }
        }
        i.events.retain(|e| !matches!(e, egui::Event::Key { .. }));
        if cancelled {
            pending = None;
            return Captured::Cancelled;
        }
        match pending {
            Some(sc) if i.keys_down.is_empty() && i.modifiers.is_none() => {
                pending = None;
                Captured::Key(sc)
            }
            _ => Captured::Nothing,
        }
    });
    match pending {
        Some(sc) => ctx.data_mut(|d| {
            d.insert_temp(capture_id(), sc);
        }),
        None => reset_capture(ctx),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_paste_that_brought_nothing_is_noticed() {
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        let mut w = PasteWatch::default();
        assert!(!w.swallowed(&[egui::Event::Paste("a".into())]));
        assert!(
            !w.swallowed(&[key(egui::Key::V, false)]),
            "the paste arrived"
        );
        assert!(
            w.swallowed(&[key(egui::Key::V, false)]),
            "a press without a paste"
        );
        assert!(!w.swallowed(&[key(egui::Key::V, true), key(egui::Key::V, false)]));
        assert!(!w.swallowed(&[key(egui::Key::C, false)]));
        assert!(
            w.swallowed(&[key(egui::Key::Insert, false)]),
            "Shift+Insert"
        );
    }

    #[test]
    fn every_key_roundtrips_through_egui() {
        assert_eq!(
            Key::ALL.len(),
            egui::Key::ALL.len(),
            "key sets differ in size"
        );
        for &k in Key::ALL {
            assert_eq!(key_from_egui(key_to_egui(k)), k, "{k:?}");
        }
        for &k in egui::Key::ALL {
            assert_eq!(key_to_egui(key_from_egui(k)), k, "{k:?}");
            assert_eq!(key_from_egui(k).name(), k.name());
        }
    }

    #[test]
    fn names_match_egui_from_name() {
        for s in [
            "Esc",
            "KeyA",
            "Digit3",
            "NumpadEnter",
            "⏴",
            "−",
            "Backquote",
            "OSLeft",
        ] {
            assert_eq!(
                egui::Key::from_name(s).map(key_from_egui),
                Key::from_name(s),
                "{s}"
            );
        }
    }

    fn press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn pressed(id: &str, events: Vec<egui::Event>) -> bool {
        let km = Keymap::defaults();
        let ctx = egui::Context::default();
        let mut hit = false;
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| hit = ui.input_mut(|i| editor_pressed(&km, i, id)),
        );
        out.textures_delta.clear();
        hit
    }

    #[test]
    fn alt_editor_keys_ignore_altgr_and_other_modifiers() {
        let alt = egui::Modifiers::ALT;
        let altgr = egui::Modifiers {
            alt: true,
            ctrl: true,
            command: true,
            ..Default::default()
        };
        assert!(pressed("editor.copy", vec![press(egui::Key::C, alt)]));
        assert!(pressed("editor.cut", vec![press(egui::Key::X, alt)]));
        assert!(!pressed("editor.copy", vec![press(egui::Key::C, altgr)]));
        assert!(!pressed("editor.cut", vec![press(egui::Key::X, altgr)]));
        assert!(!pressed(
            "editor.copy",
            vec![press(egui::Key::C, egui::Modifiers::NONE)]
        ));
        let alt_shift = egui::Modifiers::ALT | egui::Modifiers::SHIFT;
        assert!(pressed(
            "editor.dup_up",
            vec![press(egui::Key::ArrowUp, alt_shift)]
        ));
        assert!(!pressed(
            "editor.dup_up",
            vec![press(egui::Key::ArrowUp, alt)]
        ));
        assert!(pressed(
            "editor.line_up",
            vec![press(egui::Key::ArrowUp, alt)]
        ));
    }

    #[test]
    fn a_ctrl_alt_press_that_typed_text_loses_its_modifiers() {
        let altgr = egui::Modifiers {
            alt: true,
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let mut ev = vec![
            press(egui::Key::Num8, altgr),
            egui::Event::Text("[".into()),
            press(egui::Key::E, altgr),
            press(egui::Key::C, egui::Modifiers::ALT),
            egui::Event::Text("c".into()),
        ];
        typing_presses(&mut ev);
        assert_eq!(ev[0], press(egui::Key::Num8, egui::Modifiers::NONE));
        assert_eq!(
            ev[2],
            press(egui::Key::E, altgr),
            "no text: still a shortcut"
        );
        assert_eq!(
            ev[3],
            press(egui::Key::C, egui::Modifiers::ALT),
            "Alt alone is kept"
        );
    }

    #[test]
    fn a_press_that_fell_back_to_its_physical_key_teaches_its_label() {
        crate::keys::set_key_labels(Vec::new());
        let key = |k: egui::Key, p: egui::Key, m: egui::Modifiers| egui::Event::Key {
            key: k,
            physical_key: Some(p),
            pressed: true,
            repeat: false,
            modifiers: m,
        };
        let none = egui::Modifiers::NONE;
        assert!(!learn_labels(&[
            key(egui::Key::Minus, egui::Key::Slash, none),
            egui::Event::Text("-".into())
        ]));
        assert!(!learn_labels(&[
            key(
                egui::Key::Semicolon,
                egui::Key::Semicolon,
                egui::Modifiers::SHIFT
            ),
            egui::Event::Text("Ö".into())
        ]));
        assert!(learn_labels(&[
            key(egui::Key::Semicolon, egui::Key::Semicolon, none),
            egui::Event::Text("ö".into())
        ]));
        assert_eq!(crate::keys::key_label(Key::Semicolon), "Ö");
        crate::keys::set_key_labels(Vec::new());
    }

    #[test]
    fn the_windows_key_state_comes_from_the_press_not_the_live_keyboard() {
        let altgr = egui::Modifiers {
            alt: true,
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let s = press_state(altgr, 1);
        assert_eq!(
            (s[0x11], s[0xA2], s[0x12], s[0xA5]),
            (0x80, 0x80, 0x80, 0x80)
        );
        assert_eq!((s[0x10], s[0x14]), (0, 1), "no shift, CapsLock toggle kept");
        assert_eq!(press_state(egui::Modifiers::SHIFT, 0)[0x10], 0x80);
    }

    #[test]
    fn ime_output_teaches_no_label() {
        crate::keys::set_key_labels(Vec::new());
        let ev = [
            egui::Event::Ime(egui::ImeEvent::Commit("。".into())),
            egui::Event::Key {
                key: egui::Key::Period,
                physical_key: Some(egui::Key::Period),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::Text("。".into()),
        ];
        assert!(!learn_labels(&ev));
        crate::keys::set_key_labels(Vec::new());
    }

    #[test]
    fn altgr_typing_teaches_no_label() {
        let ev = [
            press(egui::Key::AltRight, egui::Modifiers::NONE),
            egui::Event::Key {
                key: egui::Key::CloseBracket,
                physical_key: Some(egui::Key::CloseBracket),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::Text("~".into()),
        ];
        assert!(!learn_labels(&ev), "AltGr++ types ~ but the key is +");
    }

    #[test]
    fn a_press_followed_by_text_is_no_altgr_shortcut() {
        use egui::{Key as K, Modifiers as M};
        let ctx = egui::Context::default();
        let mut got = Vec::new();
        for events in [
            vec![key(K::AltRight, true, M::NONE)],
            vec![key(K::Q, true, M::NONE), egui::Event::Text("@".into())],
        ] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| got = ui.input(|i| presses(i).into_iter().map(|p| p.1).collect()),
            );
            out.textures_delta.clear();
        }
        assert_eq!(got, [Shortcut::new(Mods::NONE, Key::Q)]);
    }

    #[test]
    fn recording_skips_a_press_that_types_text() {
        use egui::{Event::Text, Key as K, Modifiers as M};
        assert_eq!(
            captures(vec![
                vec![key(K::AltRight, true, M::NONE)],
                vec![key(K::Q, true, M::NONE), Text("@".into())],
                vec![key(K::Q, false, M::NONE), key(K::AltRight, false, M::NONE)],
            ]),
            [None, None, None],
            "AltGr+Q types @, it is no shortcut"
        );
        let alt_c = Shortcut::new(Mods::ALT, Key::C);
        assert_eq!(
            captures(vec![
                vec![key(K::C, true, M::ALT), Text("c".into())],
                vec![key(K::C, false, M::ALT)],
            ]),
            [None, Some(Some(alt_c))],
            "Alt+C sends its letter on Linux and still records"
        );
    }

    #[test]
    fn a_fired_altgr_binding_removes_its_key_press() {
        use egui::{Key as K, Modifiers as M};
        let km = Keymap::build(&std::collections::BTreeMap::from([(
            "tab.new".to_string(),
            vec!["Ctrl+Alt+ArrowLeft".to_string()],
        )]));
        let ctx = egui::Context::default();
        let mut left = 0;
        let mut hits = Vec::new();
        for events in [
            vec![key(K::AltRight, true, M::NONE)],
            vec![key(K::ArrowLeft, true, M::NONE)],
        ] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    hits = dispatch(&km, ui.ctx());
                    left = ui.input(|i| {
                        i.events
                            .iter()
                            .filter(|e| {
                                matches!(
                                    e,
                                    egui::Event::Key {
                                        key: K::ArrowLeft,
                                        ..
                                    }
                                )
                            })
                            .count()
                    });
                },
            );
            out.textures_delta.clear();
        }
        assert_eq!(hits.len(), 1, "AltGr+Left is Ctrl+Alt+Left");
        assert_eq!(left, 0, "the caret does not also move");
    }

    #[test]
    fn mods_roundtrip() {
        for b in 0u8..16 {
            let m = Mods::from_bits(b);
            let e = mods_to_egui(m);
            assert_eq!(
                (e.alt, e.shift, e.command, e.ctrl),
                (m.alt, m.shift, m.command, m.ctrl)
            );
            assert_eq!(mods_from_egui(&e), m);
        }
    }

    fn key(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn captures(frames: Vec<Vec<egui::Event>>) -> Vec<Option<Option<Shortcut>>> {
        let ctx = egui::Context::default();
        frames
            .into_iter()
            .map(|events| {
                let mut got = None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        got = match capture(ui.ctx()) {
                            Captured::Nothing => None,
                            Captured::Cancelled => Some(None),
                            Captured::Key(sc) => Some(Some(sc)),
                        }
                    },
                );
                out.textures_delta.clear();
                got
            })
            .collect()
    }

    #[test]
    fn altgr_counts_as_ctrl_alt() {
        use egui::{Key as K, Modifiers as M};
        let ctrl_alt_q = Shortcut::new(mods_from_egui(&(M::COMMAND | M::ALT)).normalized(), Key::Q);
        assert_eq!(
            captures(vec![
                vec![key(K::AltRight, true, M::NONE), key(K::Q, true, M::NONE)],
                vec![key(K::Q, false, M::NONE), key(K::AltRight, false, M::NONE)],
            ]),
            [None, Some(Some(ctrl_alt_q))],
            "AltGr alone is no key; AltGr+Q records Ctrl+Alt+Q"
        );
        let ctx = egui::Context::default();
        let mut got = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                events: vec![key(K::AltRight, true, M::NONE), key(K::Q, true, M::NONE)],
                ..Default::default()
            },
            |ui| got = ui.input(|i| presses(i).into_iter().map(|p| p.1).collect()),
        );
        out.textures_delta.clear();
        assert_eq!(
            got.last()
                .map(|s| Shortcut::new(s.mods.normalized(), s.key)),
            Some(ctrl_alt_q)
        );
        out = ctx.run_ui(
            egui::RawInput {
                events: vec![key(K::Q, true, M::ALT)],
                ..Default::default()
            },
            |ui| got = ui.input(|i| presses(i).into_iter().map(|p| p.1).collect()),
        );
        out.textures_delta.clear();
        assert!(!got[0].mods.ctrl, "plain Alt stays Alt");
    }

    #[test]
    fn capture_waits_until_every_key_is_released() {
        use egui::{Event::ModifiersChanged, Key as K, Modifiers as M};
        let ctrl_k = Some(Some(Shortcut::new(
            mods_from_egui(&M::COMMAND).normalized(),
            Key::K,
        )));
        assert_eq!(
            captures(vec![
                vec![ModifiersChanged(M::COMMAND), key(K::K, true, M::COMMAND)],
                vec![key(K::K, false, M::COMMAND)],
                vec![ModifiersChanged(M::NONE)],
            ]),
            [None, None, ctrl_k]
        );
        assert_eq!(
            captures(vec![
                vec![ModifiersChanged(M::COMMAND), key(K::K, true, M::COMMAND)],
                vec![ModifiersChanged(M::NONE)],
                vec![key(K::K, false, M::NONE)],
            ]),
            [None, None, ctrl_k],
            "modifier released first keeps the chord"
        );
        assert_eq!(
            captures(vec![vec![
                ModifiersChanged(M::COMMAND),
                key(K::K, true, M::COMMAND),
                key(K::K, false, M::COMMAND),
                ModifiersChanged(M::NONE),
            ]]),
            [ctrl_k]
        );
        assert_eq!(
            captures(vec![vec![
                key(K::F9, true, M::NONE),
                key(K::F9, false, M::NONE)
            ]]),
            [Some(Some(Shortcut::new(Mods::default(), Key::F9)))]
        );
    }

    #[test]
    fn capture_cancels_on_escape_and_forgets_on_focus_loss() {
        use egui::{Event::ModifiersChanged, Key as K, Modifiers as M};
        assert_eq!(
            captures(vec![vec![key(K::Escape, true, M::NONE)]]),
            [Some(None)]
        );
        assert_eq!(
            captures(vec![
                vec![ModifiersChanged(M::COMMAND), key(K::K, true, M::COMMAND)],
                vec![egui::Event::WindowFocused(false)],
                vec![],
            ]),
            [None, None, None]
        );
    }

    #[test]
    fn reset_capture_drops_the_pending_chord() {
        let ctx = egui::Context::default();
        let run = |events: Vec<egui::Event>, reset: bool| {
            let mut got = false;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    if reset {
                        reset_capture(ui.ctx());
                    } else {
                        got = matches!(capture(ui.ctx()), Captured::Key(_));
                    }
                },
            );
            out.textures_delta.clear();
            got
        };
        assert!(!run(
            vec![key(egui::Key::K, true, egui::Modifiers::NONE)],
            false
        ));
        assert!(capture_pending(&ctx).is_some());
        run(vec![], true);
        assert!(capture_pending(&ctx).is_none());
        assert!(!run(
            vec![key(egui::Key::K, false, egui::Modifiers::NONE)],
            false
        ));
    }
}
