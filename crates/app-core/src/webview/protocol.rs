use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ToHelper {
    Open {
        url: String,
    },
    Back,
    Forward,
    Reload,
    Focus,
    Close,
    Resize {
        w: u32,
        h: u32,
        scale: f32,
    },
    FrameDone,
    Repaint,
    Move {
        x: f32,
        y: f32,
        mods: u32,
    },
    Button {
        x: f32,
        y: f32,
        button: u32,
        down: bool,
        mods: u32,
    },
    Leave,
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        mods: u32,
    },
    Key {
        key: String,
        down: bool,
        mods: u32,
    },
    Text {
        text: String,
    },
    FocusPage {
        focus: bool,
    },
    Copy {
        cut: bool,
    },
    MenuSelect {
        index: Option<u32>,
    },
}

pub const SHIFT: u32 = 1;
pub const CTRL: u32 = 2;
pub const ALT: u32 = 4;

pub fn shm_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|d| !d.is_empty())
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuItem {
    pub label: String,
    pub enabled: bool,
    pub selected: bool,
    pub group: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum FromHelper {
    Ready,
    Url {
        url: String,
    },
    Title {
        title: String,
    },
    Loading {
        loading: bool,
    },
    Error {
        message: String,
    },
    Closed,
    Frame {
        shm: String,
        w: u32,
        h: u32,
        rects: Vec<[u32; 4]>,
    },
    Cursor {
        cursor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<String>,
    },
    Menu {
        items: Vec<MenuItem>,
        rect: [i32; 4],
    },
    MenuClosed,
    Copied {
        text: String,
    },
    Windowed {
        reason: String,
    },
    Popup {
        url: String,
    },
}

pub fn encode<T: Serialize>(m: &T) -> String {
    let mut s = serde_json::to_string(m).unwrap_or_default();
    s.push('\n');
    s
}

pub fn decode<T: for<'de> Deserialize<'de>>(line: &str) -> Option<T> {
    serde_json::from_str(line.trim()).ok()
}

pub fn is_offered_link(u: &str) -> bool {
    u.len() <= 8192 && is_web_url(u)
}

pub fn is_web_url(u: &str) -> bool {
    let t = u.trim_start();
    let l = t.get(..8).unwrap_or(t).to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip_as_one_line_each() {
        for m in [
            ToHelper::Open {
                url: "https://a.b/c?d=\"e\"\n".into(),
            },
            ToHelper::Back,
            ToHelper::Forward,
            ToHelper::Reload,
            ToHelper::Focus,
            ToHelper::Close,
            ToHelper::Resize {
                w: 800,
                h: 600,
                scale: 1.45,
            },
            ToHelper::FrameDone,
            ToHelper::Button {
                x: 1.5,
                y: 2.0,
                button: 1,
                down: true,
                mods: CTRL | SHIFT,
            },
            ToHelper::Key {
                key: "Enter".into(),
                down: false,
                mods: 0,
            },
            ToHelper::Text {
                text: "a\nb".into(),
            },
            ToHelper::MenuSelect { index: None },
        ] {
            let line = encode(&m);
            assert!(
                line.ends_with('\n') && line.matches('\n').count() == 1,
                "{line:?}"
            );
            assert_eq!(decode::<ToHelper>(&line), Some(m));
        }
        for m in [
            FromHelper::Ready,
            FromHelper::Url {
                url: "https://x".into(),
            },
            FromHelper::Title {
                title: "T\u{e9}".into(),
            },
            FromHelper::Loading { loading: true },
            FromHelper::Error {
                message: "no".into(),
            },
            FromHelper::Closed,
            FromHelper::Frame {
                shm: "/run/user/1000/x.shm".into(),
                w: 2,
                h: 3,
                rects: vec![[0, 0, 2, 3]],
            },
            FromHelper::Menu {
                items: vec![MenuItem {
                    label: "One".into(),
                    enabled: true,
                    selected: false,
                    group: false,
                }],
                rect: [1, 2, 3, 4],
            },
            FromHelper::Windowed {
                reason: "no surface".into(),
            },
            FromHelper::Popup {
                url: "https://a.b/".into(),
            },
            FromHelper::Cursor {
                cursor: "pointer".into(),
                link: Some("https://a.b/".into()),
            },
        ] {
            assert_eq!(decode::<FromHelper>(&encode(&m)), Some(m));
        }
    }

    #[test]
    fn wire_format_is_stable() {
        assert_eq!(
            encode(&ToHelper::Open {
                url: "https://x".into()
            }),
            "{\"cmd\":\"open\",\"url\":\"https://x\"}\n"
        );
        assert_eq!(
            decode::<FromHelper>("{\"event\":\"loading\",\"loading\":false}\r\n"),
            Some(FromHelper::Loading { loading: false })
        );
        assert_eq!(decode::<FromHelper>("Gtk-WARNING: something"), None);
        assert_eq!(decode::<FromHelper>("{\"event\":\"unknown\"}"), None);
        assert_eq!(
            decode::<FromHelper>("{\"event\":\"cursor\",\"cursor\":\"text\"}"),
            Some(FromHelper::Cursor {
                cursor: "text".into(),
                link: None
            })
        );
    }

    #[test]
    fn only_http_and_https_are_web_urls() {
        for u in ["http://a", "HTTPS://a.b", " https://x"] {
            assert!(is_web_url(u), "{u}");
        }
        for u in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
            "ftp://a",
            "",
            "https:/x",
            "é",
        ] {
            assert!(!is_web_url(u), "{u}");
        }
        let long = format!("https://a/{}", "x".repeat(8192));
        assert!(
            is_offered_link("https://a/b")
                && !is_offered_link(&long)
                && !is_offered_link("data:text/html,x")
        );
    }
}
