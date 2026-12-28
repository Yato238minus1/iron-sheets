use super::super::fixture::{archive, xlsx};
use super::*;
use std::time::{Duration, Instant};

fn load(p: &Path) -> Result<Book, Error> {
    super::load(p, &Stop::default())
}

fn cells(s: &Sheet) -> Vec<(usize, usize, &str)> {
    (0..s.rows)
        .flat_map(|r| s.row(r).map(move |c| (r, c.col, c.text)))
        .collect()
}

fn at(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let t = tempfile::tempdir().expect("dir");
    let p = t.path().join(name);
    (t, p)
}

#[test]
fn xlsx_cells_are_read_as_shown() {
    let (_t, p) = at("a.xlsx");
    xlsx(
        &p,
        &[
            (
                "First",
                "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"C1\" t=\"s\"><v>1</v></c></row>\
                 <row r=\"3\"><c r=\"A3\" s=\"1\"><v>1234.5</v></c><c r=\"B3\" s=\"2\"><v>45943</v></c>\
                 <c r=\"C3\" t=\"b\"><v>1</v></c><c r=\"D3\" t=\"e\"><v>#DIV/0!</v></c><c r=\"E3\"><f>1/4</f><v>0.25</v></c></row>",
            ),
            ("!Hidden", "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>"),
            ("Empty", ""),
        ],
        &["#,##0.00", "dd.mm.yyyy"],
        &["Name", "a &amp; b"],
    );
    let b = load(&p).expect("load");
    assert!(!b.cut);
    let names: Vec<_> = b.sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["First", "Empty"]);
    let s = &b.sheets[0];
    assert_eq!((s.rows, s.cols()), (3, 5));
    assert_eq!(
        cells(s),
        [
            (0, 0, "Name"),
            (0, 2, "a & b"),
            (2, 0, "1,234.50"),
            (2, 1, "13.10.2025"),
            (2, 2, "TRUE"),
            (2, 3, "#DIV/0!"),
            (2, 4, "0.25"),
        ]
    );
    assert_eq!(s.row(2).filter(|c| c.number).count(), 3);
    assert_eq!(s.widths, [8, 10, 5, 7, 4]);
    assert_eq!((b.sheets[1].rows, b.sheets[1].cols()), (0, 0));
}

fn sheet(rows: &[&[&str]]) -> Sheet {
    let mut s = Sheet::default();
    let mut room = Room::default();
    for (r, row) in rows.iter().enumerate() {
        for (c, t) in row.iter().enumerate() {
            assert!(room.put(&mut s, (r as u32, c as u32), t, false));
        }
    }
    s
}

#[test]
fn copied_cells_are_tab_separated_and_quoted() {
    let s = sheet(&[
        &["a", "", "c"],
        &["", "x\ty"],
        &["say \"hi\"", "", "l1\nl2"],
    ]);
    assert_eq!(
        s.tsv(0..3, 0..3).expect("small"),
        "a\t\tc\n\t\"x\ty\"\t\n\"say \"\"hi\"\"\"\t\t\"l1\nl2\""
    );
    assert_eq!(s.tsv(0..1, 2..3).expect("small"), "c");
    assert_eq!(s.tsv(1..2, 0..1).expect("small"), "");
    assert_eq!(
        s.tsv(0..99, 0..1).expect("small"),
        "a\n\n\"say \"\"hi\"\"\""
    );
}

const ODS: &str = "<office:document-content xmlns:office=\"o\" xmlns:table=\"t\" xmlns:text=\"x\" xmlns:draw=\"d\"><office:body><office:spreadsheet>";

fn ods_file(p: &std::path::Path, inner: &str) {
    let xml = format!("{ODS}{inner}</office:spreadsheet></office:body></office:document-content>");
    archive(p, &[("content.xml", xml.as_bytes())]);
}

#[test]
fn ods_shows_the_stored_text_and_repeats_cells() {
    let (_t, p) = at("a.ods");
    ods_file(
        &p,
        "<table:table table:name=\"T &amp; 1\"><table:table-row table:number-rows-repeated=\"2\">\
         <table:table-cell office:value-type=\"float\" office:value=\"1234.5\"><text:p>1.234,50 €</text:p></table:table-cell>\
         <table:table-cell table:number-columns-repeated=\"2\"/>\
         <table:table-cell table:number-columns-repeated=\"2\" office:value-type=\"string\"><office:annotation><text:p>note</text:p></office:annotation><text:p>a<text:s text:c=\"2\"/>&lt;b&gt;&#228;</text:p><text:p><text:span>two</text:span></text:p></table:table-cell>\
         </table:table-row><table:table-row table:number-rows-repeated=\"1048574\"><table:table-cell table:number-columns-repeated=\"16384\"/></table:table-row></table:table>",
    );
    let b = load(&p).expect("load");
    let s = &b.sheets[0];
    assert_eq!(
        (s.name.as_str(), s.rows, s.cols(), b.cut),
        ("T & 1", 2, 5, false)
    );
    let row = |r| {
        [
            (r, 0, "1.234,50 €"),
            (r, 3, "a  <b>ä\ntwo"),
            (r, 4, "a  <b>ä\ntwo"),
        ]
    };
    assert_eq!(cells(s), [row(0), row(1)].concat());
    assert_eq!(
        s.row(0).map(|c| c.number).collect::<Vec<_>>(),
        [true, false, false]
    );
}

#[test]
fn a_repeated_cell_bomb_stops_at_the_cell_limit() {
    let (_t, p) = at("b.ods");
    ods_file(
        &p,
        "<table:table table:name=\"B\"><table:table-row table:number-rows-repeated=\"1048576\"><table:table-cell table:number-columns-repeated=\"16384\"><text:p>x</text:p></table:table-cell></table:table-row></table:table>",
    );
    let b = load(&p).expect("load");
    assert!(b.cut);
    assert_eq!(b.sheets[0].cells.len(), MAX_CELLS);
}

#[test]
fn zip_bombs_and_oversized_parts_are_refused() {
    let (t, p) = at("bomb.xlsx");
    let zeros = vec![b' '; 40 << 20];
    archive(&p, &[("xl/styles.xml", &zeros)]);
    assert!(matches!(load(&p), Err(Error::TooLarge)));
    let large = vec![b' '; 65 << 20];
    archive(&p, &[("xl/SharedStrings.XML", &large)]);
    assert!(matches!(load(&p), Err(Error::TooLarge)));
    let many: Vec<_> = (0..7).map(|i| format!("xl/media/{i}.bin")).collect();
    let parts: Vec<(&str, &[u8])> = many.iter().map(|n| (n.as_str(), &zeros[..])).collect();
    archive(&p, &parts);
    assert!(std::fs::metadata(&p).expect("meta").len() < 2 << 20);
    assert!(matches!(load(&p), Err(Error::TooLarge)));
    let names: Vec<_> = (0..=super::super::MAX_ENTRIES)
        .map(|i| i.to_string())
        .collect();
    let parts: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
    archive(&p, &parts);
    assert!(matches!(load(&p), Err(Error::TooLarge)));
    drop(t);
}

#[test]
fn broken_files_give_an_error_and_never_panic() {
    let (t, p) = at("a.xlsx");
    xlsx(
        &p,
        &[(
            "S",
            "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>7</v></c><c r=\"B1\"><v>x</v></c></row>",
        )],
        &["0.0"],
        &["a"],
    );
    let _ = load(&p);
    let good = std::fs::read(&p).expect("read");
    let q = t.path().join("cut.xlsx");
    for n in (0..good.len()).step_by(37) {
        std::fs::write(&q, &good[..n]).expect("write");
        assert!(load(&q).is_err(), "cut at {n}");
        let mut bad = good.clone();
        bad[n] ^= 0xff;
        std::fs::write(&q, &bad).expect("write");
        let _ = load(&q);
    }
    for (name, data) in [
        ("e.xlsx", &b"\xD0\xCF\x11\xE0rest"[..]),
        ("e.xls", b"\xD0\xCF\x11\xE0rest"),
        ("e.ods", b"not a zip"),
        ("0.xls", b""),
    ] {
        let q = t.path().join(name);
        std::fs::write(&q, data).expect("write");
        let e = load(&q).expect_err(name);
        assert_eq!(matches!(e, Error::Encrypted), name == "e.xlsx", "{e:?}");
    }
    assert!(matches!(
        load(&t.path().join("none.xlsx")),
        Err(Error::Io(_))
    ));
    let q = t.path().join("x.ods");
    archive(&q, &[("content.xml", b"<a><b></a>")]);
    assert!(load(&q).is_err());
    archive(&q, &[("other.xml", b"<a/>")]);
    assert!(load(&q).is_err());
}

type Rec = (u16, Vec<u8>);

fn number(id: u16, r: u8, c: u8, xf: u8, v: f64) -> Rec {
    let mut d = vec![r, 0, c, 0, xf, 0];
    d.extend(v.to_le_bytes());
    (id, d)
}

fn xls_bytes(globals: &[Rec], sheets: &[&str], cells: &[Rec]) -> Vec<u8> {
    let bof = |kind: u8| {
        (
            0x809,
            vec![0, 6, kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        )
    };
    let xf = |fmt: u8| {
        let mut x = vec![0; 20];
        x[2] = fmt;
        (0xE0, x)
    };
    let mut all = vec![bof(5), xf(0), xf(14), xf(20)];
    all.extend(globals.iter().cloned());
    let size = |r: &[Rec]| r.iter().map(|r| r.1.len() + 4).sum::<usize>();
    let names: usize = sheets.iter().map(|n| n.len() + 12).sum();
    let at = (size(&all) + names + 4) as u32;
    for name in sheets {
        let mut sheet = at.to_le_bytes().to_vec();
        sheet.extend([0, 0, name.len() as u8, 0]);
        sheet.extend(name.as_bytes());
        all.push((0x85, sheet));
    }
    all.push((0x0A, Vec::new()));
    all.push(bof(0x10));
    all.extend(cells.iter().cloned());
    all.push((0x0A, Vec::new()));
    let mut out = Vec::new();
    for (id, data) in &all {
        out.extend(id.to_le_bytes());
        out.extend((data.len() as u16).to_le_bytes());
        out.extend(data);
    }
    out
}

fn write_xls(p: &Path, stream: &[u8]) {
    let mut f = cfb::create(p).expect("cfb");
    let mut s = f.create_stream("/Workbook").expect("stream");
    std::io::Write::write_all(&mut s, stream).expect("write");
    drop(s);
    f.flush().expect("flush");
}

fn xls_file(p: &Path, cut: Option<usize>, flip: Option<usize>) -> usize {
    let mut label = vec![1, 0, 2, 0, 0, 0, 2, 0, 0];
    label.extend(b"hi");
    let cells = [
        number(0x203, 0, 0, 0, 2.5),
        number(0x203, 1, 1, 1, 45_943.0),
        (0x204, label),
    ];
    let mut head = xls_bytes(&[], &["Old"], &cells);
    let len = head.len();
    head.truncate(cut.unwrap_or(len));
    if let Some(b) = flip.and_then(|i| head.get_mut(i)) {
        *b ^= 0xff;
    }
    write_xls(p, &head);
    len
}

fn sst(count: u32, strings: &[u8]) -> Rec {
    let mut d = [count.to_le_bytes(), count.to_le_bytes()].concat();
    d.extend(strings);
    (0xFC, d)
}

fn from_sst(r: u16, i: u8) -> Rec {
    let [a, b] = r.to_le_bytes();
    (0xFD, vec![a, b, 0, 0, 0, 0, i, 0, 0, 0])
}

#[test]
fn old_xls_strings_formulas_and_times_are_read() {
    let (_t, p) = at("a.xls");
    let mut wide = vec![5, 0, 1];
    wide.extend("he".encode_utf16().flat_map(u16::to_le_bytes));
    let first = [&[2, 0, 8, 1, 0, b'a', b'b', 9, 9, 9, 9][..], &wide].concat();
    let globals = [sst(2, &first), (0x3C, b"\0llo".to_vec())];
    let formula = |r: u8, value: [u8; 8]| {
        let mut d = vec![r, 0, 1, 0, 0, 0];
        d.extend(value);
        d.extend([0; 6]);
        d.extend([3, 0, 0x1E, 7, 0]);
        (0x06, d)
    };
    let cells = [
        from_sst(0, 0),
        from_sst(1, 1),
        number(0x203, 2, 0, 2, 0.0),
        number(0x203, 3, 0, 2, 0.5),
        formula(0, 1.5f64.to_le_bytes()),
        formula(1, [0, 0, 0, 0, 0, 0, 0xFF, 0xFF]),
        (0x207, b"\x04\0\0text".to_vec()),
        formula(2, [1, 0, 1, 0, 0, 0, 0xFF, 0xFF]),
    ];
    write_xls(&p, &xls_bytes(&globals, &["S"], &cells));
    assert_eq!(
        cells_of(&load(&p).expect("load")),
        [
            (0, 0, "ab"),
            (0, 1, "1.5"),
            (1, 0, "hello"),
            (1, 1, "text"),
            (2, 0, "00:00:00"),
            (2, 1, "TRUE"),
            (3, 0, "12:00:00"),
        ]
    );
    let old_epoch = [(0x22, vec![1, 0])];
    let day = [number(0x203, 0, 0, 1, 366.0)];
    write_xls(&p, &xls_bytes(&old_epoch, &["S"], &day));
    assert_eq!(cells_of(&load(&p).expect("load")), [(0, 0, "1905-01-01")]);
}

fn cells_of(b: &Book) -> Vec<(usize, usize, &str)> {
    cells(&b.sheets[0])
}

#[test]
fn hostile_xls_files_are_refused_before_they_are_read() {
    let (_t, p) = at("a.xls");
    let load = |stream: &[u8]| {
        write_xls(&p, stream);
        load(&p)
    };
    let twice = xls_bytes(&[], &["A", "B"], &[number(0x203, 0, 0, 0, 1.0)]);
    assert!(matches!(load(&twice), Err(Error::TooLarge)));
    let mut long = 8000u16.to_le_bytes().to_vec();
    long.push(0);
    long.extend([b'x'; 8000]);
    let cells: Vec<_> = (0..17_000).map(|r| from_sst(r, 0)).collect();
    let copies = xls_bytes(&[sst(1, &long)], &["A"], &cells);
    assert!(copies.len() < 1 << 20);
    assert!(matches!(load(&copies), Err(Error::TooLarge)));
    let labels = vec![(0x204, vec![0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0]); 2100];
    let claims = xls_bytes(&[], &["A"], &labels);
    assert!(matches!(load(&claims), Err(Error::TooLarge)));
    let secret = xls_bytes(&[(0x2F, vec![1, 0, 1, 0])], &["A"], &[]);
    assert!(matches!(load(&secret), Err(Error::Encrypted)));
}

#[test]
fn old_xls_files_are_read_and_broken_ones_never_panic() {
    let (_t, p) = at("a.xls");
    let len = xls_file(&p, None, None);
    let b = load(&p).expect("load");
    assert_eq!(b.sheets[0].name, "Old");
    assert_eq!(
        cells(&b.sheets[0]),
        [(0, 0, "2.5"), (1, 1, "2025-10-13"), (1, 2, "hi")]
    );
    for i in 0..len {
        xls_file(&p, Some(i), None);
        let _ = load(&p);
        xls_file(&p, None, Some(i));
        let _ = load(&p);
    }
}

#[test]
fn copying_two_far_apart_cells_does_not_fill_the_memory() {
    let (_t, p) = at("far.xlsx");
    let far = "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row><row r=\"1048576\"><c r=\"XFD1048576\"><v>2</v></c></row>";
    xlsx(&p, &[("Far", far)], &[], &[]);
    let b = load(&p).expect("load");
    let s = &b.sheets[0];
    assert_eq!((s.rows, s.cols()), (1 << 20, 1 << 14));
    assert_eq!(s.tsv(0..s.rows, 0..s.cols()), None);
    assert_eq!(s.tsv(0..1, 0..2).as_deref(), Some("1\t"));
}

#[test]
fn ods_cells_past_the_last_column_cost_nothing() {
    let (_t, p) = at("wide.ods");
    let past = "<table:table-cell><text:p>x</text:p></table:table-cell>".repeat(5000);
    ods_file(
        &p,
        &format!(
            "<table:table table:name=\"W\"><table:table-row table:number-rows-repeated=\"1048576\"><table:table-cell table:number-columns-repeated=\"16384\"/>{past}</table:table-row></table:table>"
        ),
    );
    let start = Instant::now();
    let b = load(&p).expect("load");
    assert!(b.sheets[0].cells.is_empty() && !b.cut);
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn hidden_ods_sheets_are_left_out() {
    let (_t, p) = at("h.ods");
    let table = |name: &str, style: &str| {
        format!(
            "<table:table table:name=\"{name}\" table:style-name=\"{style}\"><table:table-row><table:table-cell><text:p>x</text:p></table:table-cell></table:table-row></table:table>"
        )
    };
    let style = |name: &str, on: bool| {
        format!(
            "<style:style style:name=\"{name}\"><style:table-properties table:display=\"{on}\"/></style:style>"
        )
    };
    let xml = format!(
        "<d xmlns:table=\"t\" xmlns:text=\"x\" xmlns:style=\"s\">{}{}{}{}{}</d>",
        style("a", true),
        style("b", false),
        table("One", "a"),
        table("Two", "b"),
        table("Three", "a"),
    );
    archive(&p, &[("content.xml", xml.as_bytes())]);
    let b = load(&p).expect("load");
    let names: Vec<_> = b.sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["One", "Three"]);
}

#[test]
fn hostile_styles_are_refused() {
    let (_t, p) = at("s.xlsx");
    let row = [("S", "<row r=\"1\"><c r=\"A1\" s=\"1\"><v>5</v></c></row>")];
    xlsx(&p, &row, &vec!["0.0"; 60_000], &[]);
    assert_eq!(cells_of(&load(&p).expect("load")), [(0, 0, "5.0")]);
    xlsx(&p, &row, &vec!["0.0"; 70_000], &[]);
    assert!(matches!(load(&p), Err(Error::TooLarge)));
    let long = "0".repeat(1100);
    xlsx(&p, &row, &[&long], &[]);
    assert!(matches!(load(&p), Err(Error::TooLarge)));
    let styles = |inner: &str| {
        archive(
            &p,
            &[("xl/styles.xml", format!("<s>{inner}</s>").as_bytes())],
        );
        check_styles(&mut open_zip(&p, &Stop::default(), true).expect("zip"))
    };
    assert!(styles(&"<xf/>".repeat(2 * MAX_STYLES)).is_ok());
    assert!(matches!(
        styles(&"<xf/>".repeat(2 * MAX_STYLES + 1)),
        Err(Error::TooLarge)
    ));
    let font = format!("<font><name val=\"{}\"/></font>", "f".repeat(1100));
    assert!(matches!(styles(&font), Err(Error::TooLarge)));
}

#[test]
fn one_sheet_part_listed_many_times_is_refused() {
    let (_t, p) = at("again.xlsx");
    let mut x = 1u64;
    let mut noise = || {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        format!("{x:x}")
    };
    let noise: String = (0..60_000).map(|_| noise()).collect();
    let part = format!("<worksheet><!--{noise}--><sheetData/></worksheet>");
    let file = |n: usize| {
        let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let list: String = (0..n)
            .map(|i| format!("<sheet name=\"s{i}\" sheetId=\"{i}\" r:id=\"r\"/>"))
            .collect();
        let book = format!("<workbook xmlns:r=\"{rel}\"><sheets>{list}</sheets></workbook>");
        let rels = format!(
            "<Relationships><Relationship Id=\"r\" Type=\"{rel}/worksheet\" Target=\"worksheets/a.xml\"/></Relationships>"
        );
        let root = format!(
            "<Relationships><Relationship Id=\"r\" Type=\"{rel}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
        );
        archive(
            &p,
            &[
                ("_rels/.rels", root.as_bytes()),
                ("xl/workbook.xml", book.as_bytes()),
                ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
                ("xl/worksheets/a.xml", part.as_bytes()),
            ],
        );
        load(&p)
    };
    assert_eq!(file(1).expect("once").sheets.len(), 1);
    assert!(file(200).is_err());
}

#[test]
fn a_stopped_load_ends() {
    let stop = Stop::default();
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let (t, p) = at("a.xlsx");
    xlsx(&p, &[("S", "")], &[], &[]);
    assert!(super::load(&p, &stop).is_err());
    let q = t.path().join("a.xls");
    xls_file(&q, None, None);
    assert!(super::load(&q, &stop).is_err());
}

#[test]
fn a_repeat_count_of_zero_counts_as_one() {
    let (_t, p) = at("zero.ods");
    let cells = "<table:table-cell table:number-columns-repeated=\"0\"><text:p>x</text:p></table:table-cell>";
    let cells = cells.repeat(20_000);
    ods_file(
        &p,
        &format!(
            "<table:table table:name=\"Z\"><table:table-row table:number-rows-repeated=\"0\">{cells}</table:table-row><table:table-row table:number-rows-repeated=\"300\">{cells}</table:table-row></table:table>"
        ),
    );
    let b = load(&p).expect("load");
    let s = &b.sheets[0];
    assert_eq!(
        (s.cols(), s.row(0).count()),
        (MAX_COLS as usize, MAX_COLS as usize)
    );
    assert_eq!(s.cells.len(), 301 * MAX_COLS as usize);
}

#[test]
fn an_encrypted_xls_says_so_whatever_its_strings_look_like() {
    let (_t, p) = at("secret.xls");
    let noise: Vec<u8> = (0..400u32).map(|i| (i * 167 + 91) as u8).collect();
    let globals = [(0x2F, vec![1, 0, 1, 0]), sst(3, &noise)];
    write_xls(&p, &xls_bytes(&globals, &["A"], &[]));
    assert!(matches!(load(&p), Err(Error::Encrypted)));
}

#[test]
fn one_stray_value_in_the_last_cell_of_an_xls_opens() {
    let (_t, p) = at("stray.xls");
    let mut last = number(0x203, 0, 255, 0, 2.0);
    last.1[..2].copy_from_slice(&u16::MAX.to_le_bytes());
    let cells = [number(0x203, 0, 0, 0, 1.0), last];
    write_xls(&p, &xls_bytes(&[], &["A"], &cells));
    let b = load(&p).expect("load");
    let s = &b.sheets[0];
    assert_eq!((s.rows, s.cols(), s.cells.len()), (65_536, 256, 2));
}
