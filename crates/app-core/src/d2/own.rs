use crate::child::{Limits, find, run};
use crate::i18n::{fill, tr};
use iron_sheets_core::config::{AppConfig, D2Layout, D2ProgramUse};
use parking_lot::Mutex;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};

type Version = (u32, u32);

const OLDEST: Version = (0, 10);
const LOOPS_ITSELF: Version = (0, 12);
const TIME: Duration = Duration::from_secs(8);
const MAX_OUTPUT: usize = 64 << 20;
const DARK_THEME: &str = "200";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Program {
    pub path: String,
    pub always: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Wish {
    pub dark: bool,
    pub moving: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Defaults {
    pub layout: D2Layout,
    pub theme: Option<i64>,
    pub dark_theme: Option<i64>,
    pub sketch: bool,
}

impl Defaults {
    pub fn of(c: &AppConfig) -> Self {
        Defaults {
            layout: c.d2_layout,
            theme: c.d2_theme.parse().ok(),
            dark_theme: c.d2_dark_theme.parse().ok(),
            sketch: c.d2_sketch,
        }
    }
}

pub fn chosen(c: &AppConfig) -> Option<Program> {
    (c.d2_program != D2ProgramUse::Never).then(|| Program {
        path: c.d2_program_path.trim().to_string(),
        always: c.d2_program == D2ProgramUse::Always,
    })
}

pub fn installed() -> bool {
    find("d2").is_some()
}

fn version(text: &str) -> Option<Version> {
    let word = text.split_whitespace().find(|w| w.contains('.'))?;
    let mut parts = word.trim_start_matches('v').split(['.', '-']);
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn checked(path: &PathBuf, cancelled: &impl Fn() -> bool) -> Result<Version, String> {
    static GOOD: Mutex<Option<(PathBuf, Option<SystemTime>, Version)>> = Mutex::new(None);
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if let Some((known, at, version)) = &*GOOD.lock()
        && (known, at) == (path, &changed)
    {
        return Ok(*version);
    }
    let limits = Limits {
        timeout: TIME / 2,
        output: 4096,
    };
    let out = run(
        Command::new(path).arg("--version"),
        limits,
        cancelled,
        |_| Ok(()),
    )?;
    let out = String::from_utf8_lossy(&out);
    match version(&out) {
        Some(v) if v >= OLDEST => {
            *GOOD.lock() = Some((path.clone(), changed, v));
            Ok(v)
        }
        Some((a, b)) => Err(fill(
            tr("the D2 program is version {version}; 0.10 or newer is needed"),
            &[("version", &format!("{a}.{b}"))],
        )),
        None => Err(tr("the chosen program does not answer like D2").into()),
    }
}

impl Program {
    pub fn draw(
        &self,
        source: &str,
        wish: Wish,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<u8>, String> {
        let path = if self.path.is_empty() {
            find("d2").ok_or_else(|| tr("no d2 program was found on PATH").to_string())?
        } else {
            PathBuf::from(&self.path)
        };
        if !path.is_absolute() {
            return Err(tr("the path of the D2 program must be absolute").into());
        }
        let version = checked(&path, &cancelled)?;
        let moves = wish.moving && source.contains("animate");
        let mut cmd = Command::new(&path);
        cmd.current_dir(std::env::temp_dir())
            .env("D2_ALLOW_PRIVATE_NETWORK", "false")
            .args(["--allow-local-files=false", "--timeout=8"]);
        if moves {
            cmd.arg("--stdout-format=gif");
        } else {
            cmd.args(["--stdout-format=png", "--animate-interval=0", "--target="]);
        }
        if moves && version < LOOPS_ITSELF && !source.contains("animate-interval") {
            cmd.arg("--animate-interval=1000");
        }
        if wish.dark && !["theme-id", "theme:"].iter().any(|t| source.contains(t)) {
            cmd.arg(format!("--theme={DARK_THEME}"));
        }
        let limits = Limits {
            timeout: TIME,
            output: MAX_OUTPUT,
        };
        let text = source.to_string();
        let out = run(cmd.args(["-", "-"]), limits, cancelled, move |w| {
            w.write_all(text.as_bytes())
        })?;
        if out.starts_with(b"\x89PNG") || out.starts_with(b"GIF8") {
            Ok(out)
        } else {
            Err(tr("the D2 program returned no picture").into())
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn fake(dir: &std::path::Path, version: &str, body: &str) -> Program {
        let path = dir.join("d2");
        let script = format!(
            "#!/bin/sh\ncd '{}'\nif [ \"$1\" = --version ]; then echo '{version}'; exit 0; fi\necho \"$@\" > args\ncat > input\n{body}\n",
            dir.display()
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        Program {
            path: path.to_string_lossy().into_owned(),
            always: true,
        }
    }

    #[test]
    fn the_program_gets_the_text_and_safe_flags_only() {
        let dir = tempfile::tempdir().unwrap();
        let p = fake(dir.path(), "v0.12.0", "printf '\\211PNG rest'");
        let src = "a -> b: $(touch gone); `touch gone`\n";
        let out = p.draw(src, Wish::default(), || false);
        assert_eq!(out, Ok(b"\x89PNG rest".to_vec()));
        let read = |n: &str| std::fs::read_to_string(dir.path().join(n)).unwrap();
        assert_eq!(read("input"), src);
        let want = "--allow-local-files=false --timeout=8 --stdout-format=png --animate-interval=0 --target= - -\n";
        assert_eq!(read("args"), want);
        assert!(!dir.path().join("gone").exists());
        let wish = Wish {
            dark: true,
            moving: true,
        };
        let _ = p.draw("a -> b: {style.animated: true}", wish, || false);
        assert!(read("args").contains("=gif --theme=200 - -"));
        let own = "vars.d2-config.theme: aubergine\na -> b: {style.animated: true}";
        let _ = p.draw(own, wish, || false);
        assert!(read("args").contains("=gif - -"));
        let dir = tempfile::tempdir().unwrap();
        let p = fake(dir.path(), "v0.11.3", "printf 'GIF8'");
        let _ = p.draw("a -> b: {style.animated: true}", wish, || false);
        let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
        assert!(args.contains("=gif --animate-interval=1000 --theme=200 - -"));
    }

    #[test]
    fn old_wrong_and_failing_programs_are_named() {
        for (version, body, want) in [
            ("v0.6.9", "", "0.6; 0.10 or newer"),
            ("hello", "", "does not answer like D2"),
            ("0.10.1", "echo text", "no picture"),
            ("0.10.1", "echo 'err: bad key' >&2; exit 1", "bad key"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let e = fake(dir.path(), version, body).draw("a", Wish::default(), || false);
            assert!(e.as_ref().unwrap_err().contains(want), "{e:?}");
        }
        let gone = Program {
            path: "/no/such/d2".into(),
            always: false,
        };
        assert!(gone.draw("a", Wish::default(), || false).is_err());
    }

    #[test]
    fn versions_are_read() {
        assert_eq!(version("v0.12.0"), Some((0, 12)));
        assert_eq!(version("0.10.1-HEAD\n"), Some((0, 10)));
        assert_eq!(version("d2"), None);
    }
}
