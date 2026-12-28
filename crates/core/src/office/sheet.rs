use super::numfmt::{Format, general};
use super::{Error, MAX_NAME, Source, Stop, Zip, damaged, go_on, guarded, open_zip, part};
use calamine::{Data, DataRef, Reader, SheetType, SheetVisible};
use calamine::{Xls, XlsError, XlsOptions, Xlsx, XlsxError};
use quick_xml::events::{BytesStart, Event};
use rustc_hash::{FxHashMap, FxHashSet};
use std::io::{BufReader, Cursor};
use std::path::Path;
use std::rc::Rc;

pub const MAX_ROWS: u32 = 1 << 20;
pub const MAX_COLS: u32 = 1 << 14;
pub(super) const MAX_CELLS: usize = 5_000_000;
const MAX_SEEN: usize = 4 * MAX_CELLS;
const MAX_STYLES: usize = 1 << 16;
const MAX_STYLE_NAME: usize = 1024;
const MAX_FORMATS: usize = 10_000;
pub(super) const MAX_TEXT: usize = 256 << 20;
const MAX_SHEETS: usize = 256;
const MAX_COPY: usize = 50_000_000;

#[derive(Debug, Clone, Copy)]
struct Cell {
    row: u32,
    col: u16,
    number: bool,
    at: u32,
    len: u32,
}

#[derive(Debug, Default)]
pub struct Sheet {
    pub name: String,
    pub rows: usize,
    pub widths: Vec<u16>,
    text: String,
    cells: Vec<Cell>,
}

#[derive(Debug, Default)]
pub struct Book {
    pub sheets: Vec<Sheet>,
    pub cut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown<'a> {
    pub col: usize,
    pub text: &'a str,
    pub number: bool,
}

impl Sheet {
    pub fn cols(&self) -> usize {
        self.widths.len()
    }

    pub fn row(&self, row: usize) -> impl Iterator<Item = Shown<'_>> {
        let from = self.cells.partition_point(|c| (c.row as usize) < row);
        self.cells[from..]
            .iter()
            .take_while(move |c| c.row as usize == row)
            .map(|c| Shown {
                col: usize::from(c.col),
                text: &self.text[c.at as usize..][..c.len as usize],
                number: c.number,
            })
    }

    pub fn tsv(
        &self,
        rows: std::ops::Range<usize>,
        cols: std::ops::Range<usize>,
    ) -> Option<String> {
        let mut out = String::new();
        let last = rows.end.min(self.rows);
        if last.saturating_sub(rows.start).saturating_mul(cols.len()) > MAX_COPY {
            return None;
        }
        for r in rows.start..last {
            let mut at = cols.start;
            for c in self.row(r).filter(|c| cols.contains(&c.col)) {
                out.extend(std::iter::repeat_n('\t', c.col - at));
                at = c.col;
                if c.text.contains(['\t', '\n', '\r', '"']) {
                    out.push('"');
                    out.push_str(&c.text.replace('"', "\"\""));
                    out.push('"');
                } else {
                    out.push_str(c.text);
                }
            }
            out.extend(std::iter::repeat_n('\t', (cols.end - 1).saturating_sub(at)));
            if r + 1 < last {
                out.push('\n');
            }
        }
        Some(out)
    }

    fn finish(&mut self) {
        if !self.cells.is_sorted_by_key(|c| (c.row, c.col)) {
            self.cells.sort_by_key(|c| (c.row, c.col));
        }
        self.cells.shrink_to_fit();
        self.text.shrink_to_fit();
    }
}

struct Room {
    cells: usize,
    text: usize,
}

impl Default for Room {
    fn default() -> Self {
        Room {
            cells: MAX_CELLS,
            text: MAX_TEXT,
        }
    }
}

impl Room {
    fn put(&mut self, s: &mut Sheet, (row, col): (u32, u32), text: &str, number: bool) -> bool {
        if text.is_empty() || row >= MAX_ROWS || col >= MAX_COLS {
            return true;
        }
        if self.cells == 0 || self.text < text.len() {
            return false;
        }
        self.cells -= 1;
        self.text -= text.len();
        s.cells.push(Cell {
            row,
            col: col as u16,
            number,
            at: s.text.len() as u32,
            len: text.len() as u32,
        });
        s.text.push_str(text);
        s.rows = s.rows.max(row as usize + 1);
        let col = col as usize;
        if s.widths.len() <= col {
            s.widths.resize(col + 1, 0);
        }
        let shown = text.lines().next().unwrap_or_default().chars();
        s.widths[col] = s.widths[col].max(shown.take(60).count() as u16);
        true
    }
}

pub fn load(path: &Path, stop: &Stop) -> Result<Book, Error> {
    guarded(|| {
        let ext = path.extension().unwrap_or_default().to_ascii_lowercase();
        let mut book = if ext == "xls" {
            xls(path, stop)
        } else if ext == "ods" {
            ods(open_zip(path, stop, true)?, stop)
        } else {
            check_styles(&mut open_zip(path, stop, true)?)?;
            xlsx(path, stop)
        }?;
        for s in &mut book.sheets {
            s.finish();
        }
        Ok(book)
    })
}

fn visible(sheets: &[calamine::Sheet]) -> Vec<String> {
    let shown =
        |s: &&calamine::Sheet| s.visible == SheetVisible::Visible && s.typ == SheetType::WorkSheet;
    sheets
        .iter()
        .filter(shown)
        .map(|s| s.name.clone())
        .collect()
}

fn named(name: String) -> Sheet {
    Sheet {
        name,
        ..Default::default()
    }
}

fn check_styles(zip: &mut Zip) -> Result<(), Error> {
    let names = zip
        .files
        .file_names()
        .flatten()
        .map(std::borrow::Cow::into_owned);
    let styles = |n: &String| n.to_ascii_lowercase().ends_with("styles.xml");
    let names: Vec<String> = names.filter(styles).collect();
    for name in names {
        let Some(xml) = part(zip, &name)? else {
            continue;
        };
        let mut xml = quick_xml::Reader::from_str(&xml);
        xml.config_mut().check_end_names = false;
        let (mut parts, mut xfs) = (0, 0);
        loop {
            match xml.read_event().map_err(damaged)? {
                Event::Start(e) | Event::Empty(e) => {
                    let name = e.local_name();
                    let mut max = MAX_NAME;
                    match name.as_ref() {
                        "xf" => xfs += 1,
                        "font" | "fill" | "border" => parts += 1,
                        "name" | "numFmt" => max = MAX_STYLE_NAME,
                        _ => {}
                    }
                    if parts > 4 * MAX_STYLES || xfs > 2 * MAX_STYLES || e.len() > max {
                        return Err(Error::TooLarge);
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
    }
    Ok(())
}

fn xlsx(path: &Path, stop: &Stop) -> Result<Book, Error> {
    let file = BufReader::new(Source::open(path, stop)?.read_each_part_once()?);
    let mut src: Xlsx<_> = calamine::open_workbook_from_rs(file).map_err(damaged)?;
    let is_1904 = src.has_1904_epoch();
    let mut book = Book::default();
    let mut room = Room::default();
    let mut formats: Vec<Rc<Format>> = Vec::new();
    let mut seen = 0;
    for name in visible(src.sheets_metadata()) {
        if book.sheets.len() == MAX_SHEETS {
            book.cut = true;
            break;
        }
        let mut cells = match src.worksheet_cells_reader(&name) {
            Ok(c) => c,
            Err(XlsxError::NotAWorksheet(_)) => continue,
            Err(e) => return Err(damaged(e)),
        };
        if formats.is_empty() {
            let mut known: FxHashMap<&str, Rc<Format>> = FxHashMap::default();
            for s in cells.styles() {
                let code = s.number_format.as_ref().map(|f| f.format_code.as_str());
                let code = code.unwrap_or_default();
                let format = known
                    .entry(code)
                    .or_insert_with(|| Rc::new(Format::parse(code)));
                formats.push(format.clone());
                if known.len() > MAX_FORMATS || formats.len() > MAX_STYLES {
                    return Err(Error::TooLarge);
                }
            }
        }
        let mut sheet = named(name);
        while let Some((cell, style)) = cells.next_cell_with_style_id().map_err(damaged)? {
            seen += 1;
            if seen > MAX_SEEN {
                book.cut = true;
                break;
            }
            let number = |v: f64| match formats.get(style) {
                Some(f) => f.show(v, is_1904),
                None => general(v),
            };
            let shown;
            let (text, num) = match cell.get_value() {
                DataRef::Empty => continue,
                DataRef::SharedString(s) => (*s, false),
                DataRef::String(s) | DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => {
                    (s.as_str(), false)
                }
                other => {
                    shown = match other {
                        DataRef::Int(i) => number(*i as f64),
                        DataRef::Float(f) => number(*f),
                        DataRef::DateTime(d) => number(d.as_f64()),
                        DataRef::Bool(b) => flag(*b).into(),
                        DataRef::Error(e) => e.to_string(),
                        _ => continue,
                    };
                    (
                        shown.as_str(),
                        !matches!(other, DataRef::Bool(_) | DataRef::Error(_)),
                    )
                }
            };
            if !room.put(&mut sheet, cell.get_position(), text, num) {
                book.cut = true;
                break;
            }
        }
        book.sheets.push(sheet);
    }
    Ok(book)
}

fn flag(b: bool) -> &'static str {
    if b { "TRUE" } else { "FALSE" }
}

fn xls(path: &Path, stop: &Stop) -> Result<Book, Error> {
    let mut options = XlsOptions::default();
    options.max_cells = MAX_SEEN;
    let file = Cursor::new(super::biff::checked(Source::open(path, stop)?)?);
    go_on(stop)?;
    let mut src = Xls::new_with_options(file, options).map_err(|e| match e {
        XlsError::Password => Error::Encrypted,
        XlsError::CellLimitExceeded { .. } => Error::TooLarge,
        e => damaged(e),
    })?;
    let is_1904 = src.has_1904_epoch();
    let mut book = Book::default();
    let mut room = Room::default();
    let day = Format::parse("yyyy-mm-dd");
    let time = Format::parse("hh:mm:ss");
    let both = Format::parse("yyyy-mm-dd hh:mm:ss");
    let span = Format::parse("[h]:mm:ss");
    for name in visible(src.sheets_metadata()) {
        if book.sheets.len() == MAX_SHEETS {
            book.cut = true;
            break;
        }
        let range = src.worksheet_range(&name).map_err(damaged)?;
        let (r0, c0) = range.start().unwrap_or_default();
        let mut sheet = named(name);
        go_on(stop)?;
        for (r, c, v) in range.used_cells() {
            let (text, number) = match v {
                Data::Int(i) => (general(*i as f64), true),
                Data::Float(f) => (general(*f), true),
                Data::DateTime(d) => {
                    let v = d.as_f64();
                    let f = if d.is_duration() {
                        &span
                    } else if v < 1.0 {
                        &time
                    } else if v.fract() == 0.0 {
                        &day
                    } else {
                        &both
                    };
                    (f.show(v, is_1904), true)
                }
                Data::Bool(b) => (flag(*b).into(), false),
                Data::Error(e) => (e.to_string(), false),
                other => (other.to_string(), false),
            };
            let at = (r0 + r as u32, c0 + c as u32);
            if !room.put(&mut sheet, at, &text, number) {
                book.cut = true;
                break;
            }
        }
        book.sheets.push(sheet);
    }
    Ok(book)
}

fn repeat(e: &BytesStart<'_>, name: &str) -> u32 {
    e.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name)
        .and_then(|a| a.value.parse().ok())
        .unwrap_or(1)
        .max(1)
}

fn attr(e: &BytesStart<'_>, name: &str) -> Option<String> {
    let mut a = e.attributes();
    let mut a = a.with_checks(false).flatten();
    let a = a.find(|a| a.key.local_name().as_ref() == name)?;
    let version = quick_xml::XmlVersion::Implicit1_0;
    Some(a.normalized_value(version).ok()?.into_owned())
}

fn ods(mut zip: Zip, stop: &Stop) -> Result<Book, Error> {
    let entry = zip.files.by_name("content.xml").map_err(damaged)?;
    let mut xml = quick_xml::Reader::from_reader(BufReader::new(entry));
    xml.config_mut().expand_empty_elements = true;
    let mut book = Book::default();
    let mut room = Room::default();
    let (mut buf, mut skip) = (Vec::new(), Vec::new());
    let (mut row, mut rows) = (0u32, 1u32);
    let (mut col, mut cols) = (0u32, 1u32);
    let mut line: Vec<(u32, u32, String, bool)> = Vec::new();
    let mut text = String::new();
    let (mut in_p, mut number, mut paras) = (false, false, 0);
    let (mut style, mut hidden) = (String::new(), FxHashSet::default());
    let mut line_len = 0;
    loop {
        buf.clear();
        let event = xml.read_event_into(&mut buf).map_err(damaged)?;
        match event {
            Event::Start(e) => match e.local_name().as_ref() {
                "annotation" | "frame" | "shapes" | "tracked-changes" | "named-expressions" => {
                    skip.clear();
                    xml.read_to_end_into(e.name(), &mut skip).map_err(damaged)?;
                }
                "style" => style = attr(&e, "name").unwrap_or_default(),
                "table-properties" if attr(&e, "display").as_deref() == Some("false") => {
                    hidden.insert(std::mem::take(&mut style));
                }
                "table" if attr(&e, "style-name").is_some_and(|s| hidden.contains(&s)) => {
                    xml.read_to_end_into(e.name(), &mut skip).map_err(damaged)?;
                }
                "table" => {
                    if book.sheets.len() == MAX_SHEETS {
                        book.cut = true;
                        return Ok(book);
                    }
                    book.sheets
                        .push(named(attr(&e, "name").unwrap_or_default()));
                    row = 0;
                }
                "table-row" => {
                    rows = repeat(&e, "number-rows-repeated");
                    col = 0;
                    line.clear();
                    line_len = 0;
                }
                "table-cell" | "covered-table-cell" => {
                    cols = repeat(&e, "number-columns-repeated");
                    let kind = attr(&e, "value-type").unwrap_or_default();
                    number = !matches!(kind.as_str(), "" | "string" | "boolean");
                    text.clear();
                    paras = 0;
                }
                "p" => {
                    if paras > 0 {
                        text.push('\n');
                    }
                    paras += 1;
                    in_p = true;
                }
                "s" if in_p && text.len() < 1 << 20 => {
                    let n = repeat(&e, "c").min(1000) as usize;
                    text.extend(std::iter::repeat_n(' ', n));
                }
                "tab" if in_p => text.push('\t'),
                "line-break" if in_p => text.push('\n'),
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "p" => in_p = false,
                "table-cell" | "covered-table-cell" => {
                    if !text.is_empty() && col < MAX_COLS {
                        line_len += text.len();
                        if line_len > room.text {
                            book.cut = true;
                            return Ok(book);
                        }
                        line.push((col, cols, std::mem::take(&mut text), number));
                    }
                    col = col.saturating_add(cols).min(MAX_COLS);
                }
                "table-row" => {
                    let end = row.saturating_add(rows).min(MAX_ROWS);
                    if let Some(sheet) = book.sheets.last_mut().filter(|_| !line.is_empty()) {
                        for r in row..end {
                            go_on(stop)?;
                            for (c, n, t, num) in &line {
                                for c in *c..c.saturating_add(*n).min(MAX_COLS) {
                                    if !room.put(sheet, (r, c), t, *num) {
                                        book.cut = true;
                                        return Ok(book);
                                    }
                                }
                            }
                        }
                    }
                    row = end;
                }
                _ => {}
            },
            Event::Text(t) if in_p => text.push_str(&t.xml10_content()),
            Event::GeneralRef(r) if in_p => {
                let c = r.resolve_char_ref().map_err(damaged)?;
                let named = quick_xml::escape::resolve_predefined_entity(&r);
                text.extend(c);
                text.push_str(named.unwrap_or_default());
            }
            Event::Eof => return Ok(book),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
