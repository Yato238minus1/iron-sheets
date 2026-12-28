use super::super::fixture::{archive, docx};
use super::*;

fn load(p: &Path) -> Result<String, Error> {
    super::load(p, &Stop::default())
}

fn at(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let t = tempfile::tempdir().expect("dir");
    let p = t.path().join(name);
    (t, p)
}

fn read(body: &str) -> String {
    let (_t, p) = at("My doc.docx");
    docx(&p, body, b"png");
    load(&p).expect("load")
}

#[test]
fn docx_paragraphs_become_markdown() {
    let md = read(
        "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>Top *1*</w:t></w:r></w:p>\
         <w:p/><w:p><w:r><w:t xml:space=\"preserve\">a </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>bo</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">ld </w:t></w:r>\
         <w:r><w:rPr><w:b w:val=\"0\"/><w:i/></w:rPr><w:t>it</w:t></w:r><w:r><w:br/><w:t>[[x]]</w:t></w:r><w:del><w:r><w:t>gone</w:t></w:r></w:del>\
         <w:ins><w:r><w:t>new</w:t></w:r></w:ins></w:p>\
         <w:p><w:hyperlink r:id=\"web\"><w:r><w:t>site</w:t></w:r></w:hyperlink><w:hyperlink r:id=\"bad\"><w:r><w:t xml:space=\"preserve\"> file</w:t></w:r></w:hyperlink><w:r><w:footnoteReference w:id=\"2\"/></w:r></w:p>\
         <w:p><w:pPr><w:pStyle w:val=\"Quote\"/></w:pPr><w:r><w:t>said</w:t></w:r></w:p>",
    );
    assert_eq!(
        md,
        "# Top \\*1\\*\n\na **bold** *it*\\\n\\[\\[x\\]\\]new\n\n[site](<https://example.org/a?b=1&c=2>) file[^1]\n\n> *said*\n\n[^1]: the note\n"
    );
}

fn item(level: usize, id: usize, t: &str) -> String {
    format!(
        "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{id}\"/></w:numPr></w:pPr><w:r><w:t>{t}</w:t></w:r></w:p>"
    )
}

#[test]
fn docx_lists_nest_and_never_become_code() {
    let list =
        item(2, 1, "deep start") + &item(1, 1, "sub") + &item(0, 2, "one") + &item(1, 2, "bul");
    assert_eq!(
        read(&list),
        "-   deep start\n    -   sub\n1.  one\n    -   bul\n"
    );
}

#[test]
fn docx_tables_keep_merged_cells_in_place_and_pictures_point_into_the_file() {
    let cell = |props: &str, t: &str| {
        format!(
            "<w:tc><w:tcPr>{props}</w:tcPr><w:p><w:r><w:t>{t}</w:t></w:r></w:p><w:p><w:r><w:t>|</w:t></w:r></w:p></w:tc>"
        )
    };
    let table = format!(
        "<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>",
        cell("<w:gridSpan w:val=\"2\"/>", "wide"),
        cell("<w:vMerge w:val=\"restart\"/>", "tall"),
        cell("", "x"),
        cell("<w:vMerge/>", "hidden"),
    );
    let pic = "<w:p><w:r><w:drawing><wp:inline><wp:extent cx=\"952500\"/><wp:docPr name=\"P\" descr=\"a [pic]\"/><a:blip r:embed=\"img\"/></wp:inline></w:drawing></w:r></w:p>";
    assert_eq!(
        read(&(table + pic)),
        "| wide<br>\\| |  | tall<br>\\| |\n| --- | --- | --- |\n| x<br>\\| |  |  |\n\n![a \\[pic\\]|100](My%20doc.docx/word/media/i.png)\n"
    );
}

#[test]
fn pictures_are_read_from_inside_the_file() {
    let (t, p) = at("a.docx");
    docx(&p, "", b"png");
    let get = |s: &str| super::super::media(&t.path().join(s));
    assert_eq!(
        get("a.docx/word/media/i.png")
            .expect("inside")
            .expect("read"),
        b"png"
    );
    assert!(get("a.docx/word/none.png").expect("inside").is_err());
    assert!(get("b/word/media/i.png").is_none());
}

#[test]
fn odt_text_lists_tables_and_notes() {
    let (_t, p) = at("a.odt");
    let xml = "<d xmlns:office=\"o\" xmlns:text=\"t\" xmlns:style=\"s\" xmlns:fo=\"f\" xmlns:table=\"b\" xmlns:draw=\"w\" xmlns:xlink=\"x\" xmlns:svg=\"v\">\
        <style:style style:name=\"B\"><style:text-properties fo:font-weight=\"bold\"/></style:style>\
        <text:list-style style:name=\"N\"><text:list-level-style-number/></text:list-style><office:body><office:text>\
        <text:h text:outline-level=\"2\">Head</text:h><text:p>a<text:s text:c=\"2\"/><text:span text:style-name=\"B\">b</text:span><text:note><text:note-body><text:p>n</text:p></text:note-body></text:note></text:p>\
        <text:list text:style-name=\"N\"><text:list-item><text:p>one</text:p><text:list><text:list-item><text:p>sub</text:p></text:list-item></text:list></text:list-item></text:list>\
        <text:p><text:a xlink:href=\"https://e.org\">l</text:a><text:a xlink:href=\"file:///etc/passwd\">f</text:a><draw:frame draw:name=\"P\" svg:width=\"2.54cm\"><draw:image xlink:href=\"Pictures/i.png\"/></draw:frame></text:p>\
        <table:table><table:table-row><table:table-cell><text:p>1</text:p></table:table-cell><table:table-cell/></table:table-row></table:table></office:text></office:body></d>";
    archive(&p, &[("content.xml", xml.as_bytes())]);
    assert_eq!(
        load(&p).expect("load"),
        "## Head\n\na  **b**[^1]\n\n1.  one\n    1.  sub\n\n[l](<https://e.org>)f![P|96](a.odt/Pictures/i.png)\n\n| 1 |  |\n| --- | --- |\n\n[^1]: n\n"
    );
}

#[test]
fn pptx_slides_follow_the_presentation_order() {
    let (_t, p) = at("a.pptx");
    let rels = |inner: &str| format!("<Relationships>{inner}</Relationships>");
    let slide = |kind: &str, t: &str| {
        format!(
            "<p:sld xmlns:p=\"p\" xmlns:a=\"a\" xmlns:r=\"r\"><p:sp><p:ph type=\"{kind}\"/><a:p><a:r><a:rPr b=\"1\"/><a:t>{t}</a:t></a:r></a:p></p:sp></p:sld>"
        )
    };
    archive(
        &p,
        &[
            ("ppt/presentation.xml", b"<p:presentation xmlns:p=\"p\" xmlns:r=\"r\"><p:sldIdLst><p:sldId id=\"256\" r:id=\"b\"/><p:sldId id=\"257\" r:id=\"a\"/></p:sldIdLst></p:presentation>"),
            ("ppt/_rels/presentation.xml.rels", rels("<Relationship Id=\"a\" Target=\"slides/slide1.xml\"/><Relationship Id=\"b\" Target=\"slides/slide2.xml\"/>").as_bytes()),
            ("ppt/slides/slide1.xml", slide("body", "second").as_bytes()),
            ("ppt/slides/slide2.xml", slide("title", "first").as_bytes()),
        ],
    );
    assert_eq!(
        load(&p).expect("load"),
        "## 1\n\n### **first**\n\n## 2\n\n**second**\n"
    );
}

#[test]
fn broken_and_hostile_documents_give_an_error_and_never_panic() {
    let (t, p) = at("a.docx");
    docx(
        &p,
        &(item(0, 1, "x") + "<w:tbl><w:tr><w:tc/></w:tr></w:tbl>"),
        b"png",
    );
    let good = std::fs::read(&p).expect("read");
    let q = t.path().join("b.docx");
    for n in (0..good.len()).step_by(41) {
        std::fs::write(&q, &good[..n]).expect("write");
        assert!(load(&q).is_err(), "cut at {n}");
        let mut bad = good.clone();
        bad[n] ^= 0xff;
        std::fs::write(&q, &bad).expect("write");
        let _ = load(&q);
    }
    for deep in ["w:sdt", "w:tbl", "w:ins", "x"] {
        let body = format!("<{deep}>").repeat(200_000) + &format!("</{deep}>").repeat(200_000);
        docx(&q, &body, b"");
        let r = load(&q);
        assert!(
            deep == "x" || deep == "w:tbl" || r.is_err(),
            "{deep}: {r:?}"
        );
    }
    docx(&q, &"<w:p/>".repeat(super::super::MAX_NODES), b"");
    assert!(matches!(load(&q), Err(Error::TooLarge)));
    let bomb = "<!DOCTYPE d [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;\">]><d>&b;</d>";
    archive(&q, &[("word/document.xml", bomb.as_bytes())]);
    assert!(load(&q).is_err());
}

#[test]
fn wide_empty_cells_do_not_fill_the_memory() {
    let (_t, p) = at("wide.docx");
    let row = "<w:tr><w:tc><w:tcPr><w:gridSpan w:val=\"999999\"/></w:tcPr></w:tc></w:tr>";
    let nested = |rows: usize| {
        let inner = row.repeat(rows);
        format!("<w:tbl><w:tr><w:tc><w:tbl>{inner}</w:tbl></w:tc></w:tr></w:tbl>")
    };
    docx(&p, &nested(30_000), b"");
    assert!(matches!(load(&p), Err(Error::TooLarge)));
    docx(&p, &nested(2), b"");
    assert!(load(&p).is_ok());
}

#[test]
fn a_very_long_link_target_is_left_out() {
    let (_t, p) = at("a.docx");
    let file = |len: usize| {
        let url = format!("https://e.org/{}", "a".repeat(len));
        let rels = format!(
            "<Relationships><Relationship Id=\"l\" Target=\"{url}\" TargetMode=\"External\"/><Relationship Id=\"i\" Target=\"{url}\"/></Relationships>"
        );
        let body = "<d xmlns:r=\"r\"><body><p><hyperlink r:id=\"l\"><r><t>x</t></r></hyperlink><r><pict><imagedata r:id=\"i\"/></pict></r></p></body></d>";
        archive(
            &p,
            &[
                ("word/document.xml", body.as_bytes()),
                ("word/_rels/document.xml.rels", rels.as_bytes()),
            ],
        );
        load(&p).expect("load")
    };
    assert!(file(100).starts_with("[x](<https://e.org/aaa"));
    assert_eq!(file(5000), "x\n");
}

#[test]
fn the_main_part_is_the_one_the_package_names() {
    let (_t, p) = at("a.docx");
    let rels = "<Relationships><Relationship Id=\"r\" Type=\"http://x/relationships/officeDocument\" Target=\"/word/document2.xml\"/></Relationships>";
    let doc = "<d><body><p><r><t>two</t></r></p></body></d>";
    archive(
        &p,
        &[
            ("_rels/.rels", rels.as_bytes()),
            ("word/document2.xml", doc.as_bytes()),
        ],
    );
    assert_eq!(load(&p).expect("load"), "two\n");
}

fn deck(p: &Path, ids: &[usize]) {
    let list: String = ids
        .iter()
        .map(|i| format!("<sldId r:id=\"s{i}\"/>"))
        .collect();
    let main = format!("<p xmlns:r=\"r\">{list}</p>");
    let last = ids.iter().max().map_or(0, |m| m + 1);
    let rels: String = (0..last)
        .map(|i| format!("<Relationship Id=\"s{i}\" Target=\"slides/{i}.xml\"/>"))
        .collect();
    let rels = format!("<Relationships>{rels}</Relationships>");
    let slide = b"<s><sp><p><r><t>x</t></r></p></sp></s>";
    let names: Vec<_> = (0..last).map(|i| format!("ppt/slides/{i}.xml")).collect();
    let mut parts: Vec<(&str, &[u8])> = vec![
        ("ppt/presentation.xml", main.as_bytes()),
        ("ppt/_rels/presentation.xml.rels", rels.as_bytes()),
    ];
    parts.extend(names.iter().map(|n| (n.as_str(), &slide[..])));
    archive(p, &parts);
}

#[test]
fn a_slide_listed_again_is_shown_once_and_too_many_are_refused() {
    let (_t, p) = at("a.pptx");
    deck(&p, &[1, 0, 1, 1, 0]);
    assert_eq!(load(&p).expect("load"), "## 1\n\nx\n\n## 2\n\nx\n");
    deck(&p, &(0..=MAX_SLIDES).collect::<Vec<_>>());
    assert!(matches!(load(&p), Err(Error::TooLarge)));
}

#[test]
fn an_encrypted_open_document_says_so() {
    let (_t, p) = at("a.odt");
    let manifest = b"<m:manifest xmlns:m=\"m\"><m:file-entry m:full-path=\"content.xml\"><m:encryption-data/></m:file-entry></m:manifest>";
    archive(
        &p,
        &[
            ("META-INF/manifest.xml", manifest),
            ("content.xml", b"\x93\x01\xff"),
        ],
    );
    assert!(matches!(load(&p), Err(Error::Encrypted)));
}

#[test]
fn a_stopped_load_ends() {
    let (_t, p) = at("a.docx");
    docx(&p, "<w:p/>", b"");
    let stop = Stop::default();
    assert!(super::load(&p, &stop).is_ok());
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(
        super::load(&p, &stop),
        Err(Error::Io(_) | Error::Damaged(_))
    ));
}

#[test]
fn large_media_do_not_count_against_the_text_of_a_document() {
    let (_t, p) = at("a.docx");
    let film = vec![0; 40 << 20];
    let names: Vec<_> = (0..7).map(|i| format!("word/media/{i}.mp4")).collect();
    let doc = b"<d><body><p><r><t>x</t></r></p></body></d>";
    let mut parts: Vec<(&str, &[u8])> = vec![("word/document.xml", doc)];
    parts.extend(names.iter().map(|n| (n.as_str(), &film[..])));
    archive(&p, &parts);
    assert_eq!(load(&p).expect("load"), "x\n");
}

#[test]
fn slides_named_like_media_count_towards_the_total() {
    let (_t, p) = at("names.pptx");
    let ids: String = (0..5)
        .map(|i| format!("<p:sldId r:id=\"r{i}\"/>"))
        .collect();
    let main = format!("<p:presentation xmlns:p=\"p\" xmlns:r=\"r\">{ids}</p:presentation>");
    let rels: String = (0..5)
        .map(|i| format!("<Relationship Id=\"r{i}\" Target=\"slides/{i}.bin\"/>"))
        .collect();
    let rels = format!("<Relationships>{rels}</Relationships>");
    let slide = format!("<a>{}</a>", " ".repeat(60 << 20));
    let names: Vec<_> = (0..5).map(|i| format!("ppt/slides/{i}.bin")).collect();
    let mut parts: Vec<(&str, &[u8])> = vec![
        ("ppt/presentation.xml", main.as_bytes()),
        ("ppt/_rels/presentation.xml.rels", rels.as_bytes()),
    ];
    parts.extend(names.iter().map(|n| (n.as_str(), slide.as_bytes())));
    archive(&p, &parts);
    assert!(matches!(load(&p), Err(Error::TooLarge)));
}
