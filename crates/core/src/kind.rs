use std::borrow::Cow;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};

pub const EXCALIDRAW: u8 = 1;
pub const PDF: u8 = 2;
pub const OFFICE: u8 = 4;
pub const SVG: u8 = 8;

static OFF: AtomicU8 = AtomicU8::new(0);

pub fn set_off(mask: u8) -> bool {
    OFF.swap(mask, Ordering::Relaxed) != mask
}

pub fn is_on(bit: u8) -> bool {
    OFF.load(Ordering::Relaxed) & bit == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FileKind {
    Markdown,
    Typst,
    Excalidraw,
    Image,
    Pdf,
    Other,
    Svg,
    Html,
    Sheet,
    Document,
    D2,
}

fn strip_excalidraw_md(name: &str) -> Option<&str> {
    const SUFFIX: &str = ".excalidraw.md";
    if cfg!(feature = "excalidraw")
        && is_on(EXCALIDRAW)
        && name.len() > SUFFIX.len()
        && name.as_bytes()[name.len() - SUFFIX.len()..].eq_ignore_ascii_case(SUFFIX.as_bytes())
    {
        Some(&name[..name.len() - SUFFIX.len()])
    } else {
        None
    }
}

impl FileKind {
    pub fn is_excalidraw_md(path: &Path) -> bool {
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| strip_excalidraw_md(n).is_some())
    }

    pub fn note_stem(path: &Path) -> Option<Cow<'_, str>> {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if let Some(stem) = strip_excalidraw_md(name) {
                return Some(Cow::Borrowed(stem));
            }
        }
        path.file_stem().map(|s| s.to_string_lossy())
    }

    pub fn from_path(path: &Path) -> FileKind {
        if Self::is_excalidraw_md(path) {
            return FileKind::Excalidraw;
        }
        match path.extension().and_then(|e| e.to_str()) {
            Some(e) => Self::from_ext(e),
            None => FileKind::Other,
        }
    }

    pub fn from_ext(ext: &str) -> FileKind {
        let mut buf = [0u8; 16];
        if ext.len() > buf.len() || !ext.is_ascii() {
            return FileKind::Other;
        }
        for (i, b) in ext.bytes().enumerate() {
            buf[i] = b.to_ascii_lowercase();
        }
        match &buf[..ext.len()] {
            b"md" | b"markdown" | b"mdown" | b"mkd" => FileKind::Markdown,
            b"typ" => FileKind::Typst,
            b"html" | b"htm" | b"xhtml" => FileKind::Html,
            #[cfg(feature = "excalidraw")]
            b"excalidraw" if is_on(EXCALIDRAW) => FileKind::Excalidraw,
            b"png" | b"jpg" | b"jpeg" | b"gif" | b"webp" | b"bmp" => FileKind::Image,
            #[cfg(feature = "d2")]
            b"d2" => FileKind::D2,
            #[cfg(feature = "svg")]
            b"svg" if is_on(SVG) => FileKind::Svg,
            b"svg" => FileKind::Image,
            #[cfg(feature = "pdf-view")]
            b"pdf" if is_on(PDF) => FileKind::Pdf,
            #[cfg(feature = "office")]
            b"xlsx" | b"xlsm" | b"xls" | b"ods" if is_on(OFFICE) => FileKind::Sheet,
            #[cfg(feature = "office")]
            b"docx" | b"odt" | b"pptx" if is_on(OFFICE) => FileKind::Document,
            _ => FileKind::Other,
        }
    }

    pub fn is_viewed(self) -> bool {
        matches!(
            self,
            FileKind::Image | FileKind::Pdf | FileKind::Sheet | FileKind::Document
        )
    }

    pub fn is_note(self) -> bool {
        matches!(
            self,
            FileKind::Markdown | FileKind::Typst | FileKind::Excalidraw
        )
    }
}

pub fn code_lang(path: &Path, first_line: &str) -> Option<String> {
    if !matches!(
        FileKind::from_path(path),
        FileKind::Other | FileKind::Svg | FileKind::Html | FileKind::D2
    ) {
        return None;
    }
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let ext = ext.to_ascii_lowercase();
        return (!matches!(ext.as_str(), "txt" | "text" | "log")).then_some(ext);
    }
    if let Some(cmd) = first_line.strip_prefix("#!") {
        let mut words = cmd.split_whitespace();
        let mut prog = words.next()?.rsplit(['/', '\\']).next()?;
        if prog == "env" {
            prog = words.find(|w| !w.starts_with('-'))?;
        }
        let prog = prog.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        return Some(if prog == "node" { "js" } else { prog }.to_string());
    }
    let name = path.file_name()?.to_str()?.trim_start_matches('.');
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_files_name_their_language() {
        let l = |p: &str, first: &str| code_lang(Path::new(p), first);
        for (p, want) in [
            ("src/main.rs", "rs"),
            ("a.PY", "py"),
            ("x.json", "json"),
            ("Cargo.toml", "toml"),
            ("run.sh", "sh"),
            ("app.js", "js"),
            ("m.c", "c"),
            ("page.HTML", "html"),
            ("old.htm", "htm"),
        ] {
            assert_eq!(l(p, "").as_deref(), Some(want), "{p}");
        }
        assert_eq!(
            l("bin/tool", "#!/usr/bin/env python3").as_deref(),
            Some("python")
        );
        assert_eq!(l("bin/tool", "#!/bin/bash -e").as_deref(), Some("bash"));
        assert_eq!(
            l("bin/tool", "#!/usr/bin/env -S node --x").as_deref(),
            Some("js")
        );
        assert_eq!(l("Makefile", "all:").as_deref(), Some("Makefile"));
        assert_eq!(l(".bashrc", "").as_deref(), Some("bashrc"));
        for p in ["a.md", "b.typ", "c.png", "notes.txt", "x.log"] {
            assert_eq!(l(p, "#!/bin/sh"), None, "{p}");
        }
    }

    #[test]
    fn kinds() {
        assert_eq!(FileKind::from_path(Path::new("a/b.MD")), FileKind::Markdown);
        assert_eq!(FileKind::from_path(Path::new("b.mkd")), FileKind::Markdown);
        assert_eq!(FileKind::from_path(Path::new("b.typ")), FileKind::Typst);
        assert_eq!(FileKind::from_path(Path::new("b.JPeG")), FileKind::Image);
        #[cfg(not(feature = "pdf-view"))]
        assert_eq!(FileKind::from_path(Path::new("b.pdf")), FileKind::Other);
        #[cfg(feature = "pdf-view")]
        assert_eq!(FileKind::from_path(Path::new("b.pdf")), FileKind::Pdf);
        assert_eq!(FileKind::from_path(Path::new("md")), FileKind::Other);
        assert_eq!(FileKind::from_path(Path::new("p.HTM")), FileKind::Html);
        assert!(!FileKind::Html.is_note());
        assert!(FileKind::Typst.is_note());
        assert!(FileKind::Excalidraw.is_note());
        assert!(!FileKind::Image.is_note());
        assert!(!FileKind::Pdf.is_note());
    }

    #[cfg(feature = "pdf-view")]
    #[test]
    fn pdf_kinds() {
        assert_eq!(FileKind::from_path(Path::new("paper.pdf")), FileKind::Pdf);
        assert_eq!(
            FileKind::from_path(Path::new("dir/PAPER.PDF")),
            FileKind::Pdf
        );
        assert!(!FileKind::Pdf.is_note());
    }

    #[test]
    fn office_kinds_need_the_feature() {
        let on = cfg!(feature = "office");
        let pick = |k| if on { k } else { FileKind::Other };
        for (p, k) in [
            ("a.XLSX", FileKind::Sheet),
            ("a.xls", FileKind::Sheet),
            ("a.ods", FileKind::Sheet),
            ("a.docx", FileKind::Document),
            ("a.odt", FileKind::Document),
            ("a.pptx", FileKind::Document),
            ("a.xlsb", FileKind::Other),
            ("a.doc", FileKind::Other),
        ] {
            let got = FileKind::from_path(Path::new(p));
            assert_eq!(got, if k == FileKind::Other { k } else { pick(k) }, "{p}");
            assert_eq!(got.is_viewed(), got != FileKind::Other);
        }
    }

    #[test]
    fn svg_kinds() {
        let k = FileKind::from_path(Path::new("dir/Logo.SVG"));
        if cfg!(feature = "svg") {
            assert_eq!(k, FileKind::Svg);
            assert_eq!(
                code_lang(Path::new("a.svg"), "<svg>").as_deref(),
                Some("svg")
            );
        } else {
            assert_eq!(k, FileKind::Image);
            assert_eq!(code_lang(Path::new("a.svg"), "<svg>"), None);
        }
        assert!(!FileKind::Svg.is_note());
    }

    #[test]
    fn d2_files_are_text_with_a_preview_only_with_the_feature() {
        let k = FileKind::from_path(Path::new("dir/Arch.D2"));
        let want = if cfg!(feature = "d2") {
            FileKind::D2
        } else {
            FileKind::Other
        };
        assert_eq!(k, want);
        assert_eq!(
            code_lang(Path::new("Arch.D2"), "a -> b").as_deref(),
            Some("d2")
        );
        assert!(!k.is_note() && !k.is_viewed());
    }

    #[cfg(feature = "excalidraw")]
    #[test]
    fn excalidraw_kinds() {
        assert_eq!(
            FileKind::from_path(Path::new("arch.excalidraw")),
            FileKind::Excalidraw
        );
        assert_eq!(
            FileKind::from_path(Path::new("arch.EXCALIDRAW")),
            FileKind::Excalidraw
        );
        assert_eq!(
            FileKind::from_path(Path::new("dir/arch.excalidraw.md")),
            FileKind::Excalidraw
        );
        assert_eq!(
            FileKind::from_path(Path::new("dir/arch.EXCALIDRAW.MD")),
            FileKind::Excalidraw
        );
        assert_eq!(
            FileKind::from_path(Path::new(".excalidraw.md")),
            FileKind::Markdown
        );
        assert_eq!(
            FileKind::note_stem(Path::new("dir/arch.excalidraw.md")).as_deref(),
            Some("arch")
        );
        assert_eq!(
            FileKind::note_stem(Path::new("dir/arch.excalidraw")).as_deref(),
            Some("arch")
        );
        assert!(FileKind::is_excalidraw_md(Path::new(
            "dir/arch.excalidraw.md"
        )));
        assert!(!FileKind::is_excalidraw_md(Path::new(
            "dir/arch.excalidraw"
        )));
    }
}
