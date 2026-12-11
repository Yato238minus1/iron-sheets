use crate::paths::AppDirs;
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};

pub const API: u32 = 1;
pub const MAX_WASM: u64 = 8 << 20;
pub const MANIFEST: &str = "plugin.toml";
pub const MANIFEST_SECTION: &str = "iron-sheets.manifest";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    pub api: u32,
    #[serde(default = "default_wasm")]
    pub wasm: String,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub events: Events,
    #[serde(default)]
    pub commands: Vec<PluginCommand>,
    #[serde(default)]
    pub panes: Vec<PluginCommand>,
    #[serde(skip)]
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Permissions {
    #[serde(default)]
    pub read: bool,
    #[serde(default)]
    pub write: bool,
    #[serde(default)]
    pub visual: bool,
    #[serde(default)]
    pub network: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Events {
    #[serde(default)]
    pub save: bool,
    #[serde(default)]
    pub doc_changed: bool,
    #[serde(default)]
    pub index: bool,
    #[serde(default)]
    pub decorate: bool,
    #[serde(default)]
    pub panel: bool,
    #[serde(default)]
    pub doc_changed_ms: Option<u64>,
}

pub const MIN_DOC_CHANGED_MS: u64 = 50;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PluginCommand {
    pub id: String,
    pub title: String,
}

fn default_wasm() -> String {
    "plugin.wasm".to_string()
}

impl Manifest {
    pub fn wasm_path(&self) -> PathBuf {
        self.dir.join(&self.wasm)
    }
}

pub fn plugins_dir(dirs: &AppDirs) -> PathBuf {
    dirs.config.join("plugins")
}

pub fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let m: Manifest =
        toml::from_str(text).map_err(|e| format!("{MANIFEST}: {}", e.message()))?;
    if !valid_id(&m.id) {
        return Err(format!(
            "id \"{}\" must be 1-40 characters a-z, 0-9 or -",
            m.id
        ));
    }
    if m.api != API {
        return Err(format!(
            "api {} needs a newer iron sheets (this one has api {API})",
            m.api
        ));
    }
    if m.permissions.network {
        return Err("network access is not supported".to_string());
    }
    for (what, list) in [("command", &m.commands), ("pane", &m.panes)] {
        if let Some(c) = list.iter().find(|c| !valid_id(&c.id)) {
            return Err(format!(
                "{what} id \"{}\" must be 1-40 characters a-z, 0-9 or -",
                c.id
            ));
        }
        if let Some((i, c)) = list
            .iter()
            .enumerate()
            .find(|(i, c)| list[..*i].iter().any(|d| d.id == c.id))
        {
            return Err(format!(
                "{what} id \"{}\" is listed twice (entry {})",
                c.id,
                i + 1
            ));
        }
    }
    if m.events.doc_changed_ms.is_some_and(|ms| ms < MIN_DOC_CHANGED_MS) {
        return Err(format!(
            "doc_changed_ms must be at least {MIN_DOC_CHANGED_MS}"
        ));
    }
    let mut parts = Path::new(&m.wasm).components();
    if !matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    ) {
        return Err(format!(
            "wasm \"{}\" must be a file name inside the plugin folder",
            m.wasm
        ));
    }
    Ok(m)
}

fn check_wasm_file(path: &Path, label: &str) -> Result<(), String> {
    match std::fs::metadata(path) {
        Ok(md) if !md.is_file() => Err(format!("{label} is not a file")),
        Ok(md) if md.len() > MAX_WASM => Err(format!(
            "{label} is {} bytes, more than the {} MB limit",
            md.len(),
            MAX_WASM >> 20
        )),
        Ok(_) => Ok(()),
        Err(e) => Err(format!("{label}: {e}")),
    }
}

pub fn parse(dir: &Path, text: &str) -> Result<Manifest, String> {
    let mut m = parse_manifest(text)?;
    m.dir = dir.to_path_buf();
    let folder = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if m.id != folder {
        return Err(format!(
            "id \"{}\" must equal the folder name \"{folder}\"",
            m.id
        ));
    }
    check_wasm_file(&m.wasm_path(), &m.wasm)?;
    Ok(m)
}

pub fn install_plugin(src: &Path, dirs: &AppDirs) -> Result<Manifest, String> {
    let md = std::fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if !md.is_file() {
        return Err(format!("{} is not a file", src.display()));
    }
    let is_manifest = src
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(MANIFEST));
    let is_wasm = src
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wasm"));
    let (text, wasm_bytes, mut manifest) = if is_manifest {
        let text = read_manifest(src).map_err(|e| format!("{MANIFEST}: {e}"))?;
        let manifest = parse_manifest(&text)?;
        let src_dir = src
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let wasm_bytes = read_wasm(&src_dir.join(&manifest.wasm), &manifest.wasm)?;
        (text, wasm_bytes, manifest)
    } else if is_wasm {
        let label = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("plugin.wasm");
        let wasm_bytes = read_wasm(src, label)?;
        let raw = extract_manifest_section(&wasm_bytes)?;
        if raw.len() as u64 > MAX_MANIFEST {
            return Err(format!(
                "{MANIFEST_SECTION} custom section is over the 64 KB limit"
            ));
        }
        let text = std::str::from_utf8(raw)
            .map_err(|_| format!("{MANIFEST_SECTION} custom section is not valid UTF-8"))?
            .to_string();
        let manifest = parse_manifest(&text)?;
        (text, wasm_bytes, manifest)
    } else {
        return Err(format!("expected {MANIFEST} or a .wasm file"));
    };
    let dest = plugins_dir(dirs).join(&manifest.id);
    std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let wasm_dest = dest.join(&manifest.wasm);
    std::fs::write(&wasm_dest, &wasm_bytes)
        .map_err(|e| format!("{}: {e}", wasm_dest.display()))?;
    let manifest_dest = dest.join(MANIFEST);
    std::fs::write(&manifest_dest, text.as_bytes())
        .map_err(|e| format!("{}: {e}", manifest_dest.display()))?;
    manifest.dir = dest;
    Ok(manifest)
}

fn read_wasm(path: &Path, label: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|e| format!("{label}: {e}"))?;
    let md = f.metadata().map_err(|e| format!("{label}: {e}"))?;
    if !md.is_file() {
        return Err(format!("{label} is not a file"));
    }
    if md.len() > MAX_WASM {
        return Err(format!(
            "{label} is {} bytes, more than the {} MB limit",
            md.len(),
            MAX_WASM >> 20
        ));
    }
    let mut bytes = Vec::with_capacity(md.len() as usize);
    f.take(MAX_WASM + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{label}: {e}"))?;
    if bytes.len() as u64 > MAX_WASM {
        return Err(format!(
            "{label} is {} bytes, more than the {} MB limit",
            bytes.len(),
            MAX_WASM >> 20
        ));
    }
    Ok(bytes)
}

fn read_leb_u32(bytes: &[u8], mut pos: usize) -> Result<(u32, usize), String> {
    let mut val: u32 = 0;
    for shift in (0..35).step_by(7) {
        let Some(&b) = bytes.get(pos) else {
            return Err("truncated LEB128 integer in WebAssembly binary".to_string());
        };
        pos += 1;
        if shift == 28 && (b & 0x70) != 0 {
            return Err("LEB128 integer overflow in WebAssembly binary".to_string());
        }
        val |= ((b & 0x7f) as u32) << shift;
        if (b & 0x80) == 0 {
            return Ok((val, pos));
        }
    }
    Err("invalid LEB128 integer in WebAssembly binary".to_string())
}

fn extract_manifest_section(bytes: &[u8]) -> Result<&[u8], String> {
    if bytes.len() < 8 || &bytes[..4] != b"\0asm" || bytes[4..8] != [1, 0, 0, 0] {
        return Err("invalid WebAssembly header".to_string());
    }
    let mut pos = 8;
    while pos < bytes.len() {
        let id = bytes[pos];
        pos += 1;
        let (sec_len, next) = read_leb_u32(bytes, pos)?;
        pos = next;
        let sec_end = pos
            .checked_add(sec_len as usize)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| "truncated WebAssembly section".to_string())?;
        let payload = &bytes[pos..sec_end];
        pos = sec_end;
        if id == 0 {
            let (name_len, name_start) = read_leb_u32(payload, 0)?;
            let name_end = name_start
                .checked_add(name_len as usize)
                .filter(|&e| e <= payload.len())
                .ok_or_else(|| "truncated WebAssembly custom section name".to_string())?;
            let name = std::str::from_utf8(&payload[name_start..name_end])
                .map_err(|_| "invalid UTF-8 in WebAssembly custom section name".to_string())?;
            if name == MANIFEST_SECTION {
                return Ok(&payload[name_end..]);
            }
        }
    }
    Err(format!(
        "wasm file has no {MANIFEST_SECTION} custom section"
    ))
}

pub fn discover(dir: &Path) -> Vec<Result<Manifest, (PathBuf, String)>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => return vec![Err((dir.to_path_buf(), e.to_string()))],
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .map(|d| {
            read_manifest(&d.join(MANIFEST))
                .map_err(|e| format!("{MANIFEST}: {e}"))
                .and_then(|text| parse(&d, &text))
                .map_err(|e| (d, e))
        })
        .collect()
}

const MAX_MANIFEST: u64 = 64 << 10;

fn read_manifest(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let f = std::fs::File::open(path)?;
    if !f.metadata()?.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    let mut text = String::new();
    f.take(MAX_MANIFEST + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_MANIFEST {
        return Err(std::io::Error::other("over the 64 KB limit"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "id = \"word-count\"\nname = \"Word count\"\nversion = \"0.1.0\"\napi = 1\n\n[permissions]\nread = true\n\n[events]\nsave = true\n\n[[commands]]\nid = \"count\"\ntitle = \"Word count: count words in note\"\n";

    fn plugin(root: &Path, folder: &str, manifest: &str, wasm: Option<u64>) -> PathBuf {
        let d = root.join(folder);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(MANIFEST), manifest).unwrap();
        if let Some(len) = wasm {
            let f = std::fs::File::create(d.join("plugin.wasm")).unwrap();
            f.set_len(len).unwrap();
        }
        d
    }

    #[test]
    fn good_manifest_parses_with_defaults() {
        let t = tempfile::tempdir().unwrap();
        plugin(t.path(), "word-count", GOOD, Some(10));
        let found = discover(t.path());
        assert_eq!(found.len(), 1);
        let m = found[0].as_ref().unwrap();
        assert_eq!(m.id, "word-count");
        assert_eq!(m.wasm, "plugin.wasm");
        assert!(m.permissions.read && !m.permissions.write);
        assert!(m.events.save && !m.events.decorate);
        assert_eq!(m.commands[0].id, "count");
        assert!(m.panes.is_empty() && m.events.doc_changed_ms.is_none());
        let with = GOOD.replace("save = true", "save = true\ndoc_changed_ms = 50")
            + "[[panes]]\nid = \"board\"\ntitle = \"Chess\"\n";
        let m = parse_manifest(&with).unwrap();
        assert_eq!((m.panes[0].id.as_str(), m.panes[0].title.as_str()), ("board", "Chess"));
        assert_eq!(m.events.doc_changed_ms, Some(50));
        assert_eq!(
            found[0].as_ref().unwrap().wasm_path(),
            t.path().join("word-count").join("plugin.wasm")
        );
    }

    #[test]
    fn manifest_table() {
        let swap = |from: &str, to: &str| GOOD.replace(from, to);
        let cases: Vec<(&str, String, Option<u64>, &str)> = vec![
            (
                "Word-Count",
                swap("word-count", "Word-Count"),
                Some(1),
                "1-40 characters",
            ),
            ("other", GOOD.to_string(), Some(1), "folder name"),
            (
                "word-count",
                swap("api = 1", "api = 2"),
                Some(1),
                "newer iron sheets",
            ),
            (
                "word-count",
                swap("read = true", "network = true"),
                Some(1),
                "network",
            ),
            ("word-count", GOOD.to_string(), None, "plugin.wasm"),
            ("word-count", GOOD.to_string(), Some(MAX_WASM + 1), "8 MB"),
            (
                "word-count",
                swap("api = 1", "api = 1\nwasm = \"../x.wasm\""),
                Some(1),
                "file name",
            ),
            (
                "word-count",
                swap("id = \"count\"", "id = \"a/b\""),
                Some(1),
                "command id",
            ),
            (
                "word-count",
                format!("{GOOD}[[commands]]\nid = \"count\"\ntitle = \"again\"\n"),
                Some(1),
                "twice",
            ),
            (
                "word-count",
                format!("{GOOD}[[panes]]\nid = \"Board\"\ntitle = \"B\"\n"),
                Some(1),
                "pane id",
            ),
            (
                "word-count",
                format!("{GOOD}[[panes]]\nid = \"b\"\ntitle = \"B\"\n[[panes]]\nid = \"b\"\ntitle = \"C\"\n"),
                Some(1),
                "pane id \"b\" is listed twice",
            ),
            (
                "word-count",
                swap("[events]", "[events]\ndoc_changed_ms = 10"),
                Some(1),
                "at least 50",
            ),
            (
                "word-count",
                swap("api = 1", "api = \"one\""),
                Some(1),
                "plugin.toml",
            ),
            (
                "word-count",
                swap("name = \"Word count\"\n", ""),
                Some(1),
                "name",
            ),
        ];
        for (folder, manifest, wasm, want) in cases {
            let t = tempfile::tempdir().unwrap();
            let d = plugin(t.path(), folder, &manifest, wasm);
            let found = discover(t.path());
            let (path, err) = found[0].as_ref().unwrap_err();
            assert_eq!(path, &d);
            assert!(err.contains(want), "{folder}: {err} lacks {want}");
        }
    }

    #[test]
    fn id_rules() {
        assert!(valid_id("a") && valid_id("abc-123") && valid_id(&"a".repeat(40)));
        for bad in ["", "A", "a_b", "a.b", "ä", "a b", &"a".repeat(41)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn discover_skips_files_reports_missing_manifest_and_sorts() {
        let t = tempfile::tempdir().unwrap();
        assert!(discover(&t.path().join("none")).is_empty());
        std::fs::write(t.path().join("stray.txt"), "x").unwrap();
        std::fs::create_dir(t.path().join("empty")).unwrap();
        let real = tempfile::tempdir().unwrap();
        plugin(real.path(), "c", &GOOD.replace("word-count", "c"), Some(1));
        #[cfg(unix)]
        std::os::unix::fs::symlink(real.path().join("c"), t.path().join("c")).unwrap();
        plugin(t.path(), "b", &GOOD.replace("word-count", "b"), Some(1));
        plugin(t.path(), "a", &GOOD.replace("word-count", "a"), Some(1));
        let found = discover(t.path());
        let ids: Vec<&str> = found
            .iter()
            .filter_map(|r| r.as_ref().ok())
            .map(|m| m.id.as_str())
            .collect();
        let want: &[&str] = if cfg!(unix) {
            &["a", "b", "c"]
        } else {
            &["a", "b"]
        };
        assert_eq!(ids, want);
        let last = found.last().unwrap().as_ref().unwrap_err();
        assert_eq!(last.0, t.path().join("empty"));
        assert!(last.1.contains(MANIFEST));
    }

    fn leb_u32(mut n: u32) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let mut b = (n & 0x7f) as u8;
            n >>= 7;
            if n != 0 {
                b |= 0x80;
            }
            out.push(b);
            if n == 0 {
                return out;
            }
        }
    }

    fn wasm_with_sections(sections: &[(u8, &[u8])]) -> Vec<u8> {
        let mut out = b"\0asm\x01\0\0\0".to_vec();
        for &(id, body) in sections {
            out.push(id);
            out.extend(leb_u32(body.len() as u32));
            out.extend_from_slice(body);
        }
        out
    }

    fn custom_section(name: &str, payload: &[u8]) -> Vec<u8> {
        let mut out = leb_u32(name.len() as u32);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn install_from_toml_with_custom_wasm_name() {
        let src = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(home.path());
        let manifest = GOOD.replace("api = 1\n", "api = 1\nwasm = \"word_count.wasm\"\n");
        std::fs::write(src.path().join(MANIFEST), &manifest).unwrap();
        std::fs::write(src.path().join("word_count.wasm"), b"\0asm\x01\0\0\0").unwrap();

        let installed = install_plugin(&src.path().join(MANIFEST), &dirs).unwrap();
        assert_eq!(installed.id, "word-count");
        assert_eq!(installed.wasm, "word_count.wasm");
        assert_eq!(installed.dir, plugins_dir(&dirs).join("word-count"));
        assert!(installed.dir.join(MANIFEST).is_file());
        assert!(installed.dir.join("word_count.wasm").is_file());

        let found = discover(&plugins_dir(&dirs));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].as_ref().unwrap().wasm, "word_count.wasm");
    }

    #[test]
    fn install_from_single_wasm_custom_section() {
        let src = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(home.path());
        let other = custom_section("other", b"ignored");
        let manifest_sec = custom_section(MANIFEST_SECTION, GOOD.as_bytes());
        let wasm = wasm_with_sections(&[(1, &[0]), (0, &other), (0, &manifest_sec)]);
        let wasm_path = src.path().join("my_build.wasm");
        std::fs::write(&wasm_path, &wasm).unwrap();

        let installed = install_plugin(&wasm_path, &dirs).unwrap();
        assert_eq!(installed.id, "word-count");
        assert_eq!(
            std::fs::read_to_string(installed.dir.join(MANIFEST)).unwrap(),
            GOOD
        );
        assert_eq!(
            std::fs::read(installed.dir.join("plugin.wasm")).unwrap(),
            wasm
        );
        let found = discover(&plugins_dir(&dirs));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].as_ref().unwrap().id, "word-count");
    }

    #[test]
    fn install_from_wasm_missing_custom_section() {
        let src = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(home.path());
        let other = custom_section("name", b"demo");
        let wasm = wasm_with_sections(&[(1, &[0]), (0, &other)]);
        let wasm_path = src.path().join("plain.wasm");
        std::fs::write(&wasm_path, &wasm).unwrap();

        let err = install_plugin(&wasm_path, &dirs).unwrap_err();
        assert!(err.contains(MANIFEST_SECTION), "{err}");
    }

    #[test]
    fn install_rejects_unsafe_or_missing_id() {
        let src = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(home.path());
        for bad_toml in [
            GOOD.replace("word-count", "../evil"),
            GOOD.replace("word-count", "a/b"),
            GOOD.replace("word-count", "a\\b"),
            GOOD.replace("id = \"word-count\"\n", ""),
        ] {
            let sec = custom_section(MANIFEST_SECTION, bad_toml.as_bytes());
            let wasm = wasm_with_sections(&[(0, &sec)]);
            let p = src.path().join("bad.wasm");
            std::fs::write(&p, &wasm).unwrap();
            let err = install_plugin(&p, &dirs).unwrap_err();
            assert!(!err.is_empty());

            std::fs::write(src.path().join(MANIFEST), &bad_toml).unwrap();
            std::fs::write(src.path().join("plugin.wasm"), b"\0asm\x01\0\0\0").unwrap();
            let err2 = install_plugin(&src.path().join(MANIFEST), &dirs).unwrap_err();
            assert!(!err2.is_empty());
        }
        assert!(!plugins_dir(&dirs).exists());
    }

    #[test]
    fn install_rejects_corrupt_wasm() {
        let src = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(home.path());
        let bad_utf8 = custom_section(MANIFEST_SECTION, &[0xff, 0xfe]);
        let bad_utf8_wasm = wasm_with_sections(&[(0, &bad_utf8)]);
        let cases: &[(&[u8], &str)] = &[
            (b"not-wasm", "header"),
            (b"\0asm\x02\0\0\0", "header"),
            (b"\0asm\x01\0\0\0\x00\x80", "truncated LEB128"),
            (
                b"\0asm\x01\0\0\0\x00\xff\xff\xff\xff\x7f",
                "LEB128 integer overflow",
            ),
            (b"\0asm\x01\0\0\0\x01\x05\x00", "truncated WebAssembly section"),
            (
                b"\0asm\x01\0\0\0\x00\x02\x05a",
                "truncated WebAssembly custom section name",
            ),
            (&bad_utf8_wasm, "not valid UTF-8"),
        ];
        for (bytes, want) in cases {
            let p = src.path().join("corrupt.wasm");
            std::fs::write(&p, bytes).unwrap();
            let err = install_plugin(&p, &dirs).unwrap_err();
            assert!(err.contains(want), "got {err:?}, want {want:?}");
        }
    }

    #[test]
    fn install_rejects_missing_wasm_and_bad_inputs() {
        let src = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(home.path());
        std::fs::write(src.path().join(MANIFEST), GOOD).unwrap();
        let err = install_plugin(&src.path().join(MANIFEST), &dirs).unwrap_err();
        assert!(err.contains("plugin.wasm"), "{err}");

        let note = src.path().join("note.md");
        std::fs::write(&note, "# Hi").unwrap();
        let err = install_plugin(&note, &dirs).unwrap_err();
        assert!(err.contains(MANIFEST), "{err}");

        let bad_sec = custom_section(MANIFEST_SECTION, b"api = \"bad\"\n");
        let wasm = wasm_with_sections(&[(0, &bad_sec)]);
        let p = src.path().join("bad_toml.wasm");
        std::fs::write(&p, &wasm).unwrap();
        let err = install_plugin(&p, &dirs).unwrap_err();
        assert!(err.contains(MANIFEST), "{err}");
    }
}
