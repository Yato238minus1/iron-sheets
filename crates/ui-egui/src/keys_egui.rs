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

fn presses(i: &egui::InputState) -> Vec<Shortcut> {
    i.events
        .iter()
        .filter_map(|e| {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
            {
                Some(Shortcut::new(
                    mods_from_egui(modifiers),
                    key_from_egui(*key),
                ))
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
        let mut hits = km.dispatch(&presses(i));
        hits.retain(&keep);
        for h in &hits {
            i.consume_shortcut(&shortcut_to_egui(&h.binding));
        }
        if hits
            .iter()
            .any(|h| h.binding.mods.alt && !h.binding.mods.command && !h.binding.mods.ctrl)
        {
            i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
        }
        hits.into_iter().map(|h| h.command).collect()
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
        for e in &i.events {
            match e {
                egui::Event::WindowFocused(false) => pending = None,
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match Captured::from_press(Shortcut::new(
                    mods_from_egui(modifiers),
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
