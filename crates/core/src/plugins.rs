use crate::paths::AppDirs;
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};

pub const API: u32 = 1;
pub const MAX_WASM: u64 = 8 << 20;
pub const MAX_ASSET: usize = 1 << 20;
pub const MAX_FONT_BYTES: usize = 8 << 20;
pub const MAX_TEX_BYTES: usize = 16 << 20;
pub const MAX_ASSETS_TOTAL: u64 = 64 << 20;
pub const MANIFEST: &str = "plugin.toml";
pub const MANIFEST_SECTION: &str = "iron-sheets.manifest";

pub const MAX_DOMAINS: usize = 32;
pub const MAX_TICK_HZ: u32 = 60;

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
    #[serde(default)]
    pub themes: Vec<PluginAsset>,
    #[serde(default)]
    pub fonts: Vec<PluginAsset>,
    #[serde(default)]
    pub textures: Vec<PluginAsset>,
    #[serde(default)]
    pub views: Vec<PluginView>,
    #[serde(default)]
    pub toolbar: Vec<PluginToolbarItem>,
    #[serde(default)]
    pub context_menu: Vec<PluginContextItem>,
    #[serde(skip)]
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Permissions {
    #[serde(default)]
    pub read: bool,
    #[serde(default)]
    pub write: bool,
    #[serde(default)]
    pub visual: bool,
    #[serde(default)]
    pub theme: bool,
    #[serde(default)]
    pub input: bool,
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub network_domains: Vec<String>,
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
    pub startup: bool,
    #[serde(default)]
    pub tick_hz: Option<u32>,
    #[serde(default)]
    pub input: bool,
    #[serde(default)]
    pub tab_switch: bool,
    #[serde(default)]
    pub theme_changed: bool,
    #[serde(default)]
    pub viewport: bool,
    #[serde(default)]
    pub context_menu: bool,
    #[serde(default)]
    pub doc_changed_ms: Option<u64>,
}

pub const MIN_DOC_CHANGED_MS: u64 = 50;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PluginCommand {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PluginAsset {
    pub id: String,
    pub file: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PluginView {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PluginToolbarItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub cmd: String,
    #[serde(default)]
    pub location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PluginContextItem {
    pub id: String,
    pub title: String,
    pub cmd: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub when_selection: bool,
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

pub fn valid_rel_asset_path(rel: &str) -> bool {
    if rel.is_empty()
        || rel.contains('\0')
        || rel.contains(':')
        || rel.starts_with('/')
        || rel.starts_with('\\')
    {
        return false;
    }
    let p = Path::new(rel);
    let mut has_normal = false;
    for c in p.components() {
        match c {
            Component::Normal(s) => {
                let s = s.to_string_lossy();
                if s.trim_end_matches([' ', '.']).is_empty() || s.contains(['\\', '/']) {
                    return false;
                }
                has_normal = true;
            }
            _ => return false,
        }
    }
    has_normal
}

pub fn valid_domain_pattern(pat: &str) -> bool {
    if pat.is_empty() || pat.len() > 253 || pat.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    if pat.contains("://") || pat.contains('/') || pat.contains(':') || pat.contains('@') {
        return false;
    }
    let host = pat.strip_prefix("*.").unwrap_or(pat);
    if pat.starts_with("*.") && !host.contains('.') {
        return false;
    }
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") || host.contains('*') {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

pub fn host_matches_domain(host: &str, pattern: &str) -> bool {
    let host = host.trim_end_matches('.');
    if let Some(base) = pattern.strip_prefix("*.") {
        let host_l = host.to_ascii_lowercase();
        let base_l = base.to_ascii_lowercase();
        host_l.len() > base_l.len()
            && host_l.ends_with(&base_l)
            && host_l.as_bytes()[host_l.len() - base_l.len() - 1] == b'.'
    } else {
        host.eq_ignore_ascii_case(pattern)
    }
}

fn check_ids<'a>(what: &str, ids: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen: Vec<&'a str> = Vec::new();
    for (i, id) in ids.enumerate() {
        if !valid_id(id) {
            return Err(format!(
                "{what} id \"{id}\" must be 1-40 characters a-z, 0-9 or -"
            ));
        }
        if seen.contains(&id) {
            return Err(format!(
                "{what} id \"{id}\" is listed twice (entry {})",
                i + 1
            ));
        }
        seen.push(id);
    }
    Ok(())
}

fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let mut m: Manifest =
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
    if m.permissions.network && m.permissions.network_domains.is_empty() {
        return Err(
            "network permission requires at least one entry in network_domains".to_string(),
        );
    }
    if m.permissions.network_domains.len() > MAX_DOMAINS {
        return Err(format!("network_domains exceeds limit of {MAX_DOMAINS}"));
    }
    for d in &mut m.permissions.network_domains {
        *d = d.trim().to_ascii_lowercase();
        if !valid_domain_pattern(d) {
            return Err(format!("invalid network domain pattern \"{d}\""));
        }
    }
    if m.events
        .tick_hz
        .is_some_and(|hz| hz == 0 || hz > MAX_TICK_HZ)
    {
        return Err(format!("tick_hz must be between 1 and {MAX_TICK_HZ}"));
    }
    check_ids("command", m.commands.iter().map(|c| c.id.as_str()))?;
    check_ids("pane", m.panes.iter().map(|c| c.id.as_str()))?;
    check_ids("view", m.views.iter().map(|v| v.id.as_str()))?;
    check_ids("theme", m.themes.iter().map(|a| a.id.as_str()))?;
    check_ids("font", m.fonts.iter().map(|a| a.id.as_str()))?;
    check_ids("texture", m.textures.iter().map(|a| a.id.as_str()))?;
    check_ids("toolbar", m.toolbar.iter().map(|t| t.id.as_str()))?;
    check_ids("context_menu", m.context_menu.iter().map(|c| c.id.as_str()))?;
    for (what, assets) in [
        ("theme", &m.themes),
        ("font", &m.fonts),
        ("texture", &m.textures),
    ] {
        for a in assets {
            if !valid_rel_asset_path(&a.file) {
                return Err(format!(
                    "{what} file \"{}\" must be a relative path inside the plugin folder",
                    a.file
                ));
            }
        }
    }
    if m.events
        .doc_changed_ms
        .is_some_and(|ms| ms < MIN_DOC_CHANGED_MS)
    {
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

struct Source {
    text: String,
    wasm: Vec<u8>,
    manifest: Manifest,
    assets: Vec<(String, Vec<u8>)>,
}

fn read_assets(manifest: &Manifest, src_dir: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let kinds = [
        (&manifest.themes, MAX_ASSET),
        (&manifest.fonts, MAX_FONT_BYTES),
        (&manifest.textures, MAX_TEX_BYTES),
    ];
    let mut assets = Vec::new();
    let mut total = 0;
    for (list, max) in kinds {
        for a in list {
            let from = src_dir.join(&a.file);
            if from.is_file() {
                let bytes = read_capped(&from, &a.file, max as u64)?;
                total += bytes.len() as u64;
                if total > MAX_ASSETS_TOTAL {
                    return Err(format!(
                        "the plugin's assets are over the {} MB limit",
                        MAX_ASSETS_TOTAL >> 20
                    ));
                }
                assets.push((a.file.clone(), bytes));
            }
        }
    }
    Ok(assets)
}

fn read_plugin_source(src: &Path) -> Result<Source, String> {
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
    if is_manifest {
        let text = read_manifest(src).map_err(|e| format!("{MANIFEST}: {e}"))?;
        let manifest = parse_manifest(&text)?;
        let src_dir = src
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let wasm = read_capped(&src_dir.join(&manifest.wasm), &manifest.wasm, MAX_WASM)?;
        let assets = read_assets(&manifest, src_dir)?;
        Ok(Source {
            text,
            wasm,
            manifest,
            assets,
        })
    } else if is_wasm {
        let label = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("plugin.wasm");
        let wasm_bytes = read_capped(src, label, MAX_WASM)?;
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
        Ok(Source {
            text,
            wasm: wasm_bytes,
            manifest,
            assets: Vec::new(),
        })
    } else {
        Err(format!("expected {MANIFEST} or a .wasm file"))
    }
}

fn write_plugin_files(source: &Source, dest: &Path) -> Result<Manifest, String> {
    let write = |path: PathBuf, bytes: &[u8]| {
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    };
    std::fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    write(dest.join(&source.manifest.wasm), &source.wasm)?;
    write(dest.join(MANIFEST), source.text.as_bytes())?;
    for (file, bytes) in &source.assets {
        let to = dest.join(file);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        write(to, bytes)?;
    }
    let mut manifest = source.manifest.clone();
    manifest.dir = dest.to_path_buf();
    Ok(manifest)
}

const SAVED_DATA: [&str; 2] = ["state.json", "kv.json"];

fn locked<R>(root: &Path, work: impl FnOnce() -> R) -> R {
    crate::instance::locked(&root.with_file_name("plugins.lock"), work)
}

fn restore_aside(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root.with_file_name("plugins.old")) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let dest = root.join(&name);
        if name.to_str().is_some_and(valid_id) && dest.symlink_metadata().is_err() {
            let _ = std::fs::create_dir_all(root);
            let _ = std::fs::rename(e.path(), dest);
        } else if name.to_str().is_some_and(|n| n.ends_with(".done")) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

pub fn recover(root: &Path) {
    locked(root, || restore_aside(root));
}

pub fn install_plugin(src: &Path, dirs: &AppDirs) -> Result<Manifest, String> {
    let source = read_plugin_source(src)?;
    let root = plugins_dir(dirs);
    locked(&root, || {
        restore_aside(&root);
        let dest = root.join(&source.manifest.id);
        if dest.symlink_metadata().is_ok() {
            return Err(taken(&source.manifest.id));
        }
        swap_in(&source, &root, &crate::ops::trash)
    })
}

fn taken(id: &str) -> String {
    format!("a plugin with the id \"{id}\" is already installed; uninstall it first")
}

pub struct Update {
    pub new: Manifest,
    pub old: Option<Manifest>,
}

pub fn update_of(src: &Path, dirs: &AppDirs) -> Result<Option<Update>, String> {
    let new = read_plugin_source(src)?.manifest;
    let root = plugins_dir(dirs);
    recover(&root);
    let dir = root.join(&new.id);
    if dir.symlink_metadata().is_err() {
        return Ok(None);
    }
    let old = read_manifest(&dir.join(MANIFEST)).ok();
    Ok(Some(Update {
        new,
        old: old.and_then(|t| parse_manifest(&t).ok()),
    }))
}

fn swap_in(
    source: &Source,
    root: &Path,
    trash: &impl Fn(&Path) -> std::io::Result<()>,
) -> Result<Manifest, String> {
    let id = &source.manifest.id;
    let dest = root.join(id);
    let staging = root.with_file_name("plugins.new").join(id);
    let old = root.with_file_name("plugins.old");
    let aside = old.join(id);
    let at = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    if staging.symlink_metadata().is_ok() {
        std::fs::remove_dir_all(&staging).map_err(|e| at(&staging, e))?;
    }
    let swap = || {
        let mut manifest = write_plugin_files(source, &staging)?;
        for file in SAVED_DATA {
            let from = dest.join(file);
            match std::fs::copy(&from, staging.join(file)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(at(&from, e)),
                _ => {}
            }
        }
        std::fs::create_dir_all(root).map_err(|e| at(root, e))?;
        let replacing = dest.symlink_metadata().is_ok();
        if replacing {
            if aside.symlink_metadata().is_ok() {
                trash(&aside).map_err(|e| at(&aside, e))?;
            }
            std::fs::create_dir_all(&old).map_err(|e| at(&old, e))?;
            std::fs::rename(&dest, &aside).map_err(|e| at(&dest, e))?;
        }
        if let Err(e) = std::fs::rename(&staging, &dest) {
            if replacing {
                let _ = std::fs::rename(&aside, &dest);
            }
            return Err(at(&dest, e));
        }
        if replacing {
            let done = old.join(format!("{id}.done"));
            let _ = std::fs::remove_dir_all(&done);
            if std::fs::rename(&aside, &done).is_ok() {
                let _ = std::fs::remove_dir_all(&done);
            }
        }
        manifest.dir = dest.clone();
        Ok(manifest)
    };
    let result = swap();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

#[derive(Debug)]
pub struct Replaced {
    pub manifest: Manifest,
    pub old_left: Option<String>,
}

fn replace_with(
    old_id: &str,
    src: &Path,
    dirs: &AppDirs,
    trash: impl Fn(&Path) -> std::io::Result<()>,
) -> Result<Replaced, String> {
    if !valid_id(old_id) {
        return Err(format!("invalid plugin id \"{old_id}\""));
    }
    let source = read_plugin_source(src)?;
    let root = plugins_dir(dirs);
    locked(&root, || {
        restore_aside(&root);
        let id = &source.manifest.id;
        if id != old_id && root.join(id).symlink_metadata().is_ok() {
            return Err(taken(id));
        }
        let manifest = swap_in(&source, &root, &trash)?;
        let old_dir = root.join(old_id);
        let old_left = (manifest.id != old_id && old_dir.symlink_metadata().is_ok())
            .then(|| trash(&old_dir).err())
            .flatten()
            .map(|e| e.to_string());
        Ok(Replaced { manifest, old_left })
    })
}

pub fn replace_plugin(old_id: &str, src: &Path, dirs: &AppDirs) -> Result<Replaced, String> {
    replace_with(old_id, src, dirs, crate::ops::trash)
}

fn read_capped(path: &Path, label: &str, max: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|e| format!("{label}: {e}"))?;
    let md = f.metadata().map_err(|e| format!("{label}: {e}"))?;
    if !md.is_file() {
        return Err(format!("{label} is not a file"));
    }
    if md.len() > max {
        return Err(format!(
            "{label} is {} bytes, more than the {} MB limit",
            md.len(),
            max >> 20
        ));
    }
    let mut bytes = Vec::with_capacity(md.len() as usize);
    f.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{label}: {e}"))?;
    if bytes.len() as u64 > max {
        return Err(format!(
            "{label} is {} bytes, more than the {} MB limit",
            bytes.len(),
            max >> 20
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
        val |= u32::from(b & 0x7f) << shift;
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
        assert_eq!(
            (m.panes[0].id.as_str(), m.panes[0].title.as_str()),
            ("board", "Chess")
        );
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
                format!(
                    "{GOOD}[[panes]]\nid = \"b\"\ntitle = \"B\"\n[[panes]]\nid = \"b\"\ntitle = \"C\"\n"
                ),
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
            (
                b"\0asm\x01\0\0\0\x01\x05\x00",
                "truncated WebAssembly section",
            ),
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

    #[test]
    fn extended_permissions_events_assets_and_domain_matching() {
        let full = r#"
id = "larp"
name = "Larp"
version = "0.2.0"
api = 1
wasm = "larp.wasm"

[permissions]
read = true
visual = true
theme = true
input = true
network = true
network_domains = ["api.open-meteo.com", "*.github.com"]

[events]
startup = true
tick_hz = 60
input = true
tab_switch = true
theme_changed = true
viewport = true
context_menu = true

[[themes]]
id = "rose"
file = "themes/rose.toml"
name = "Rosé"

[[fonts]]
id = "courier"
file = "fonts/CourierPrime.ttf"

[[textures]]
id = "noise"
file = "assets/noise.png"

[[views]]
id = "galaxy"
title = "Galaxy View"
extensions = ["md", "typ"]

[[toolbar]]
id = "toggle"
title = "Toggle Larp"
cmd = "toggle"
location = "tab_bar"

[[context_menu]]
id = "ping"
title = "Ping Selection"
cmd = "ping"
target = "editor"
when_selection = true
"#;
        let m = parse_manifest(full).unwrap();
        assert!(
            m.permissions.visual
                && m.permissions.theme
                && m.permissions.input
                && m.permissions.network
        );
        assert_eq!(
            m.permissions.network_domains,
            ["api.open-meteo.com", "*.github.com"]
        );
        assert!(
            m.events.startup && m.events.input && m.events.tab_switch && m.events.theme_changed
        );
        assert_eq!(m.events.tick_hz, Some(60));
        assert_eq!(m.themes[0].file, "themes/rose.toml");
        assert_eq!(m.fonts[0].id, "courier");
        assert_eq!(m.textures[0].id, "noise");
        assert_eq!(m.views[0].extensions, ["md", "typ"]);
        assert_eq!(m.toolbar[0].location.as_deref(), Some("tab_bar"));
        assert!(m.context_menu[0].when_selection);

        assert!(host_matches_domain(
            "api.open-meteo.com",
            "api.open-meteo.com"
        ));
        assert!(host_matches_domain(
            "API.OPEN-METEO.COM",
            "api.open-meteo.com"
        ));
        assert!(host_matches_domain("api.github.com", "*.github.com"));
        assert!(!host_matches_domain("github.com", "*.github.com"));
        assert!(!host_matches_domain("evil-github.com", "*.github.com"));

        for bad in [
            full.replace("tick_hz = 60", "tick_hz = 0"),
            full.replace("tick_hz = 60", "tick_hz = 61"),
            full.replace("themes/rose.toml", "../rose.toml"),
            full.replace("themes/rose.toml", "/etc/rose.toml"),
            full.replace(
                "[\"api.open-meteo.com\", \"*.github.com\"]",
                "[\"https://api.open-meteo.com\"]",
            ),
            full.replace("[\"api.open-meteo.com\", \"*.github.com\"]", "[\"*.com\"]"),
        ] {
            assert!(parse_manifest(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn install_from_toml_copies_declared_assets() {
        let src = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(home.path());
        std::fs::create_dir_all(src.path().join("themes")).unwrap();
        std::fs::write(
            src.path().join("themes/rose.toml"),
            "name = \"Rosé\"\nbase = \"dark\"\n",
        )
        .unwrap();
        std::fs::write(src.path().join("plugin.wasm"), b"\0asm\x01\0\0\0").unwrap();
        std::fs::write(
            src.path().join(MANIFEST),
            format!("{GOOD}\n[[themes]]\nid = \"rose\"\nfile = \"themes/rose.toml\"\n"),
        )
        .unwrap();
        let m = install_plugin(&src.path().join(MANIFEST), &dirs).unwrap();
        assert!(m.dir.join("themes/rose.toml").is_file());
    }

    #[test]
    fn replace_plugin_removes_old_files_and_preserves_on_invalid_source() {
        let src = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(home.path());

        let old_sec = custom_section(MANIFEST_SECTION, GOOD.as_bytes());
        let old_wasm = wasm_with_sections(&[(0, &old_sec)]);
        let old_src = src.path().join("old.wasm");
        std::fs::write(&old_src, &old_wasm).unwrap();
        let installed = install_plugin(&old_src, &dirs).unwrap();
        std::fs::write(installed.dir.join("stale.txt"), "old").unwrap();

        let bad_src = src.path().join("bad.wasm");
        std::fs::write(&bad_src, b"not wasm").unwrap();
        assert!(replace_with("word-count", &bad_src, &dirs, no_trash).is_err());
        assert!(installed.dir.join("stale.txt").is_file());

        let new_toml = GOOD
            .replace("word-count", "word-count-v2")
            .replace("0.1.0", "0.2.0");
        let new_sec = custom_section(MANIFEST_SECTION, new_toml.as_bytes());
        let new_wasm = wasm_with_sections(&[(0, &new_sec)]);
        let new_src = src.path().join("new.wasm");
        std::fs::write(&new_src, &new_wasm).unwrap();

        let gone = |old: &Path| std::fs::remove_dir_all(old);
        let done = replace_with("word-count", &new_src, &dirs, gone).unwrap();
        assert_eq!(done.manifest.id, "word-count-v2");
        assert!(!installed.dir.exists());
        assert!(done.manifest.dir.join("plugin.wasm").is_file());
    }

    fn toml_source(root: &Path, id: &str, extra: &str) -> PathBuf {
        let manifest = format!("{}{extra}", GOOD.replace("word-count", id));
        let d = plugin(root, id, &manifest, None);
        std::fs::write(d.join("plugin.wasm"), b"\0asm\x01\0\0\0").unwrap();
        d.join(MANIFEST)
    }

    const THEME: &str = "\n[[themes]]\nid = \"rose\"\nfile = \"rose.toml\"\n";

    fn installed_with_data(src: &Path, dirs: &AppDirs, id: &str) -> PathBuf {
        let toml = toml_source(src, id, THEME);
        std::fs::write(toml.with_file_name("rose.toml"), "rose").unwrap();
        let dir = install_plugin(&toml, dirs).unwrap().dir;
        std::fs::write(dir.join("state.json"), "state").unwrap();
        std::fs::write(dir.join("kv.json"), "kv").unwrap();
        dir
    }

    fn intact(dir: &Path) {
        for (file, want) in [
            ("state.json", "state"),
            ("kv.json", "kv"),
            ("rose.toml", "rose"),
        ] {
            let got = std::fs::read_to_string(dir.join(file));
            assert_eq!(got.ok().as_deref(), Some(want), "{file}");
        }
        assert!(dir.join(MANIFEST).is_file() && dir.join("plugin.wasm").is_file());
    }

    fn no_trash(p: &Path) -> std::io::Result<()> {
        panic!("trashed {}", p.display())
    }

    #[test]
    fn a_newer_build_keeps_the_saved_data() {
        let (src, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dirs = AppDirs::at(home.path());
        let dir = installed_with_data(src.path(), &dirs, "a");
        let new = tempfile::tempdir().unwrap();
        let toml = toml_source(new.path(), "a", THEME);
        std::fs::write(toml.with_file_name("rose.toml"), "rose").unwrap();
        std::fs::write(dir.join("stale.txt"), "old").unwrap();
        replace_with("a", &toml, &dirs, no_trash).unwrap();
        intact(&dir);
        assert!(!dir.join("stale.txt").exists());
        assert_eq!(discover(&plugins_dir(&dirs)).len(), 1);
    }

    #[test]
    fn replacing_from_the_installed_folder_keeps_the_assets() {
        let (src, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dirs = AppDirs::at(home.path());
        let dir = installed_with_data(src.path(), &dirs, "a");
        replace_with("a", &dir.join(MANIFEST), &dirs, no_trash).unwrap();
        intact(&dir);
    }

    #[test]
    fn installing_over_a_plugin_is_refused_and_names_both_versions() {
        let (src, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dirs = AppDirs::at(home.path());
        let new = tempfile::tempdir().unwrap();
        let toml = toml_source(new.path(), "a", "");
        assert!(update_of(&toml, &dirs).unwrap().is_none());
        let dir = installed_with_data(src.path(), &dirs, "a");
        assert!(install_plugin(&toml, &dirs).is_err());
        intact(&dir);
        let update = update_of(&toml, &dirs).unwrap().unwrap();
        assert_eq!(
            (update.new.id, update.old.unwrap().id),
            ("a".into(), "a".into())
        );
        std::fs::write(dir.join(MANIFEST), "id = 1").unwrap();
        assert!(update_of(&toml, &dirs).unwrap().unwrap().old.is_none());
    }

    #[test]
    fn a_failed_write_leaves_the_old_plugin() {
        let (src, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dirs = AppDirs::at(home.path());
        let dir = installed_with_data(src.path(), &dirs, "a");
        std::fs::remove_file(dir.join("kv.json")).unwrap();
        std::fs::create_dir(dir.join("kv.json")).unwrap();
        let new = tempfile::tempdir().unwrap();
        let toml = toml_source(new.path(), "a", "");
        assert!(replace_with("a", &toml, &dirs, no_trash).is_err());
        assert!(dir.join("rose.toml").is_file() && dir.join("state.json").is_file());
        assert!(dir.join("plugin.wasm").is_file() && dir.join("kv.json").is_dir());
    }

    #[test]
    fn an_oversized_asset_is_refused_before_anything_changes() {
        let (src, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dirs = AppDirs::at(home.path());
        let dir = installed_with_data(src.path(), &dirs, "a");
        let new = tempfile::tempdir().unwrap();
        let toml = toml_source(new.path(), "a", THEME);
        let big = std::fs::File::create(toml.with_file_name("rose.toml")).unwrap();
        big.set_len((1 << 20) + 1).unwrap();
        let err = replace_with("a", &toml, &dirs, no_trash).unwrap_err();
        assert!(err.contains("rose.toml") && err.contains("1 MB"), "{err}");
        intact(&dir);
    }

    #[test]
    fn replacing_one_plugin_never_takes_over_another() {
        let (src, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dirs = AppDirs::at(home.path());
        let a = installed_with_data(src.path(), &dirs, "a");
        let b = installed_with_data(src.path(), &dirs, "b");
        let new = tempfile::tempdir().unwrap();
        let toml = toml_source(new.path(), "b", "");
        let err = replace_with("a", &toml, &dirs, no_trash).unwrap_err();
        assert!(err.contains("already installed"), "{err}");
        intact(&a);
        intact(&b);
    }

    #[test]
    fn another_id_is_installed_before_the_old_plugin_goes_to_the_trash() {
        let (src, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dirs = AppDirs::at(home.path());
        let a = installed_with_data(src.path(), &dirs, "a");
        let toml = toml_source(src.path(), "c", "");
        let c = plugins_dir(&dirs).join("c");
        let done = replace_with("a", &toml, &dirs, |old| {
            assert!(old == a && c.join(MANIFEST).is_file());
            Err(std::io::Error::other("bin is full"))
        })
        .unwrap();
        assert_eq!(done.manifest.dir, c);
        assert_eq!(done.old_left.as_deref(), Some("bin is full"));
        intact(&a);
    }

    #[test]
    fn an_interrupted_swap_is_undone_and_stale_staging_is_harmless() {
        let (src, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dirs = AppDirs::at(home.path());
        let dir = installed_with_data(src.path(), &dirs, "a");
        let aside = dirs.config.join("plugins.old");
        let staging = dirs.config.join("plugins.new").join("a");
        std::fs::create_dir_all(&aside).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("state.json"), "half").unwrap();
        std::fs::rename(&dir, aside.join("a")).unwrap();
        std::fs::create_dir_all(aside.join("b.done")).unwrap();
        recover(&plugins_dir(&dirs));
        intact(&dir);
        assert!(!plugins_dir(&dirs).join("b.done").exists());
        replace_with("a", &dir.join(MANIFEST), &dirs, no_trash).unwrap();
        intact(&dir);
        assert!(!staging.exists() && !aside.join("a").exists());
    }
}
