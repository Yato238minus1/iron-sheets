use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;

pub fn archive(path: &Path, parts: &[(&str, &[u8])]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).expect("create"));
    for (name, data) in parts {
        z.start_file(*name, SimpleFileOptions::default())
            .expect("entry");
        z.write_all(data).expect("data");
    }
    z.finish().expect("zip");
}

pub fn xlsx(path: &Path, sheets: &[(&str, &str)], formats: &[&str], strings: &[&str]) {
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let rels = |inner: &str| {
        format!(
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{inner}</Relationships>"
        )
    };
    let root = rels(&format!(
        "<Relationship Id=\"r1\" Type=\"{REL}/officeDocument\" Target=\"xl/workbook.xml\"/>"
    ));
    let (mut list, mut links, mut files) = (String::new(), String::new(), Vec::new());
    for (i, (name, rows)) in sheets.iter().enumerate() {
        let n = i + 1;
        let (name, state) = name
            .strip_prefix('!')
            .map_or((*name, ""), |n| (n, " state=\"hidden\""));
        list += &format!("<sheet name=\"{name}\" sheetId=\"{n}\"{state} r:id=\"s{n}\"/>");
        links += &format!(
            "<Relationship Id=\"s{n}\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"
        );
        files.push((
            format!("xl/worksheets/sheet{n}.xml"),
            format!("<worksheet><sheetData>{rows}</sheetData></worksheet>"),
        ));
    }
    let workbook = format!("<workbook xmlns:r=\"{REL}\"><sheets>{list}</sheets></workbook>");
    let (mut fmts, mut xfs) = (String::new(), String::from("<xf numFmtId=\"0\"/>"));
    for (i, f) in formats.iter().enumerate() {
        fmts += &format!("<numFmt numFmtId=\"{}\" formatCode=\"{f}\"/>", 164 + i);
        xfs += &format!("<xf numFmtId=\"{}\"/>", 164 + i);
    }
    let styles =
        format!("<styleSheet><numFmts>{fmts}</numFmts><cellXfs>{xfs}</cellXfs></styleSheet>");
    let shared: String = strings
        .iter()
        .map(|s| format!("<si><t>{s}</t></si>"))
        .collect();
    let shared = format!("<sst>{shared}</sst>");
    let links = rels(&links);
    let mut parts: Vec<(&str, &[u8])> = vec![
        ("_rels/.rels", root.as_bytes()),
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/_rels/workbook.xml.rels", links.as_bytes()),
        ("xl/styles.xml", styles.as_bytes()),
        ("xl/sharedStrings.xml", shared.as_bytes()),
    ];
    parts.extend(files.iter().map(|(n, d)| (n.as_str(), d.as_bytes())));
    archive(path, &parts);
}

pub fn docx(path: &Path, body: &str, picture: &[u8]) {
    const NS: &str = "xmlns:w=\"w\" xmlns:r=\"r\" xmlns:a=\"a\" xmlns:wp=\"wp\"";
    let document = format!("<w:document {NS}><w:body>{body}</w:body></w:document>");
    let style = |id: &str, name: &str, more: &str| {
        format!("<w:style w:styleId=\"{id}\"><w:name w:val=\"{name}\"/>{more}</w:style>")
    };
    let styles = format!(
        "<w:styles {NS}>{}{}</w:styles>",
        style("Heading1", "heading 1", ""),
        style("Quote", "Quote", "<w:rPr><w:i/></w:rPr>"),
    );
    let level = |kind: &str| format!("<w:lvl><w:numFmt w:val=\"{kind}\"/></w:lvl>");
    let numbering = format!(
        "<w:numbering {NS}><w:abstractNum w:abstractNumId=\"0\">{}</w:abstractNum><w:abstractNum w:abstractNumId=\"1\">{}{}</w:abstractNum>\
         <w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"1\"/></w:num></w:numbering>",
        level("bullet").repeat(3),
        level("decimal"),
        level("bullet"),
    );
    let notes = format!(
        "<w:footnotes {NS}><w:footnote w:id=\"2\"><w:p><w:r><w:t>the note</w:t></w:r></w:p></w:footnote></w:footnotes>"
    );
    let rels = "<Relationships><Relationship Id=\"img\" Target=\"media/i.png\"/>\
        <Relationship Id=\"web\" Target=\"https://example.org/a?b=1&amp;c=2\" TargetMode=\"External\"/>\
        <Relationship Id=\"bad\" Target=\"file:///etc/passwd\" TargetMode=\"External\"/></Relationships>";
    archive(
        path,
        &[
            ("word/document.xml", document.as_bytes()),
            ("word/styles.xml", styles.as_bytes()),
            ("word/numbering.xml", numbering.as_bytes()),
            ("word/footnotes.xml", notes.as_bytes()),
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/media/i.png", picture),
        ],
    );
}
