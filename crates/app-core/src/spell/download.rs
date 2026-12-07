use crate::i18n::{fill, tr};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub const BASE: &str =
    "https://raw.githubusercontent.com/LibreOffice/dictionaries/libreoffice-24.8.4.2/";
const MAX_BYTES: u64 = 64 << 20;

pub struct Entry {
    pub id: &'static str,
    pub name: &'static str,
    pub src: &'static str,
}

const fn e(id: &'static str, name: &'static str, src: &'static str) -> Entry {
    Entry { id, name, src }
}

pub const CATALOG: &[Entry] = &[
    e("da_DK", "Dansk", "da_DK/da_DK"),
    e("de_AT", "Deutsch (Österreich)", "de/de_AT_frami"),
    e("de_CH", "Deutsch (Schweiz)", "de/de_CH_frami"),
    e("de_DE", "Deutsch (Deutschland)", "de/de_DE_frami"),
    e("en_AU", "English (Australia)", "en/en_AU"),
    e("en_CA", "English (Canada)", "en/en_CA"),
    e("en_GB", "English (UK)", "en/en_GB"),
    e("en_US", "English (US)", "en/en_US"),
    e("es_ES", "Español (España)", "es/es_ES"),
    e("es_MX", "Español (México)", "es/es_MX"),
    e("fr_FR", "Français", "fr_FR/fr"),
    e("it_IT", "Italiano", "it_IT/it_IT"),
    e("hu_HU", "Magyar", "hu_HU/hu_HU"),
    e("nl_NL", "Nederlands", "nl_NL/nl_NL"),
    e("nb_NO", "Norsk bokmål", "no/nb_NO"),
    e("pt_BR", "Português (Brasil)", "pt_BR/pt_BR"),
    e("pt_PT", "Português (Portugal)", "pt_PT/pt_PT"),
    e("sv_SE", "Svenska", "sv_SE/sv_SE"),
    e("tr_TR", "Türkçe", "tr_TR/tr_TR"),
    e("uk_UA", "Українська", "uk_UA/uk_UA"),
];

pub type Fetch = Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;

pub fn entry(id: &str) -> Option<&'static Entry> {
    CATALOG.iter().find(|e| e.id == id)
}

pub fn http() -> Fetch {
    Arc::new(|url: &str| {
        let tls = ureq::native_tls::TlsConnector::new().map_err(|e| e.to_string())?;
        let agent = ureq::AgentBuilder::new()
            .tls_connector(Arc::new(tls))
            .timeout(Duration::from_secs(120))
            .build();
        let resp = agent.get(url).call().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        resp.into_reader()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut out)
            .map_err(|e| e.to_string())?;
        if out.len() as u64 > MAX_BYTES {
            return Err(tr("the file is larger than 64 MB").into());
        }
        Ok(out)
    })
}

fn word_count(dic: &[u8]) -> Option<usize> {
    let dic = dic.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(dic);
    let line = dic.split(|&b| b == b'\n').next()?;
    std::str::from_utf8(line).ok()?.trim().parse().ok()
}

pub fn install(
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    e: &Entry,
    dir: &Path,
) -> Result<(), String> {
    let get = |ext: &str| {
        let url = format!("{BASE}{}.{ext}", e.src);
        fetch(&url).map_err(|err| fill(tr("{url}: {error}"), &[("url", &url), ("error", &err)]))
    };
    let aff = get("aff")?;
    let dic = get("dic")?;
    if aff.is_empty() || word_count(&dic).is_none() {
        return Err(tr("the server did not send a Hunspell dictionary").into());
    }
    let set = super::aff_encoding(&aff);
    super::decode(aff.clone(), &set)?;
    super::decode(dic.clone(), &set)?;
    let io = |err: std::io::Error| err.to_string();
    std::fs::create_dir_all(dir).map_err(io)?;
    for (ext, bytes) in [("aff", &aff), ("dic", &dic)] {
        let part = dir.join(format!("{}.{ext}.part", e.id));
        std::fs::write(&part, bytes).map_err(io)?;
        std::fs::rename(&part, dir.join(format!("{}.{ext}", e.id))).map_err(io)?;
    }
    Ok(())
}

pub fn remove(dir: &Path, id: &str) -> Result<(), String> {
    for ext in ["dic", "aff"] {
        match std::fs::remove_file(dir.join(format!("{id}.{ext}"))) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err.to_string()),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const AFF: &[u8] = b"SET UTF-8\n";
    const DIC: &[u8] = b"1\nhello\n";

    #[test]
    fn install_writes_the_pair_under_the_catalog_id() {
        let dir = tempfile::tempdir().expect("tmp");
        let e = entry("de_DE").expect("de_DE in catalog");
        let mut asked = Vec::new();
        let seen = std::sync::Mutex::new(&mut asked);
        let fetch = |url: &str| {
            seen.lock().expect("lock").push(url.to_string());
            Ok(if url.ends_with(".aff") { AFF } else { DIC }.to_vec())
        };
        install(&fetch, e, dir.path()).expect("installed");
        assert_eq!(
            std::fs::read(dir.path().join("de_DE.aff")).expect("aff"),
            AFF
        );
        assert_eq!(
            std::fs::read(dir.path().join("de_DE.dic")).expect("dic"),
            DIC
        );
        assert_eq!(
            asked,
            [
                format!("{BASE}de/de_DE_frami.aff"),
                format!("{BASE}de/de_DE_frami.dic")
            ]
        );
        remove(dir.path(), "de_DE").expect("removed");
        assert!(!dir.path().join("de_DE.dic").exists());
        assert!(!dir.path().join("de_DE.aff").exists());
        remove(dir.path(), "de_DE").expect("removing twice is fine");
    }

    #[test]
    fn a_failed_or_bogus_download_writes_nothing() {
        let dir = tempfile::tempdir().expect("tmp");
        let e = entry("en_US").expect("en_US");
        let fail = |_: &str| Err("offline".to_string());
        let err = install(&fail, e, dir.path()).expect_err("fails");
        assert!(
            err.contains("offline") && err.contains("en/en_US.aff"),
            "{err}"
        );
        let html = |_: &str| Ok(b"<html>404</html>".to_vec());
        install(&html, e, dir.path()).expect_err("not a dictionary");
        let koi8 = |url: &str| {
            Ok(if url.ends_with(".aff") {
                b"SET KOI8-R\n".to_vec()
            } else {
                b"1\n\xC1\xC2\n".to_vec()
            })
        };
        let err = install(&koi8, e, dir.path()).expect_err("unsupported encoding");
        assert!(err.contains("KOI8-R"), "{err}");
        assert_eq!(std::fs::read_dir(dir.path()).expect("dir").count(), 0);
    }

    #[test]
    fn catalog_ids_are_unique() {
        let mut ids: Vec<_> = CATALOG.iter().map(|e| e.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len());
    }
}
