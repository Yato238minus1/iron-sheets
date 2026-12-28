use crate::relink::rel_path;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileArg {
    pub target: String,
    pub built: bool,
}

#[derive(Debug, Clone, Copy)]
struct Takes {
    path: bool,
    each: bool,
    named: bool,
    built: bool,
    fresh: bool,
}

#[derive(Debug, Clone, Copy)]
enum Frame {
    Content,
    Bracket,
    Math,
    Brace,
    Paren(Option<Takes>),
    Expr { done: bool, body: bool },
    Body,
    Chain,
}

struct Scan<'a> {
    text: &'a str,
    b: &'a [u8],
    at: usize,
    frames: Vec<Frame>,
    out: Vec<(Range<usize>, FileArg)>,
    imports: Vec<Import>,
    open_string: bool,
    unclosed: bool,
}

const MAX_PATH: usize = 4096;
const URL: &[u8] = b"!#$%&*+,-./:;=?@_~'";
const KEYWORDS: &[&str] = &[
    "none", "auto", "true", "false", "not", "and", "or", "let", "set", "show", "context", "if",
    "else", "for", "in", "while", "break", "continue", "return", "import", "include", "as",
];

fn takes(name: &str) -> Option<Takes> {
    let (path, named, built) = match name {
        "image" | "read" | "csv" | "json" | "toml" | "yaml" | "cbor" | "xml" | "plugin"
        | "embed" | "attach" | "path" => (true, false, true),
        "bibliography" => (true, true, true),
        "link" => (true, false, false),
        "raw" | "cite" => (false, true, false),
        _ => return None,
    };
    Some(Takes {
        path,
        each: false,
        named,
        built,
        fresh: true,
    })
}

fn starts_ident(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn in_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

fn is_newline(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\x0B' | '\x0C' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

fn is_ident(name: &str) -> bool {
    name != "_"
        && name.starts_with(starts_ident)
        && name.chars().all(in_ident)
        && !KEYWORDS.contains(&name)
}

impl Scan<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.at).copied()
    }

    fn rest(&self) -> &str {
        self.text.get(self.at..).unwrap_or("")
    }

    fn at_ident(&self) -> bool {
        self.rest().starts_with(starts_ident)
    }

    fn step(&mut self, c: u8) {
        if !matches!(self.frames.last(), Some(Frame::Chain)) && self.comment() {
            return;
        }
        match self.frames.last() {
            None | Some(Frame::Content | Frame::Bracket) => self.markup(c),
            Some(Frame::Math) => self.math(c),
            Some(Frame::Chain) => self.chain(c),
            Some(&Frame::Expr { done, body }) => self.expr(c, done, body),
            Some(Frame::Body) => self.after_body(),
            Some(Frame::Brace | Frame::Paren(_)) => self.code(c),
        }
    }

    fn open(&mut self, frame: Frame) {
        self.frames.push(frame);
        self.at += 1;
    }

    fn comment(&mut self) -> bool {
        let rest = &self.b[self.at..];
        if rest.starts_with(b"//") {
            self.at += self.rest().find(is_newline).unwrap_or(rest.len());
            return true;
        }
        if !rest.starts_with(b"/*") {
            return false;
        }
        let (mut depth, mut i) = (1, 2);
        while depth > 0 && i < rest.len() {
            let step = match (rest[i], rest.get(i + 1)) {
                (b'/', Some(b'*')) => 1,
                (b'*', Some(b'/')) => -1,
                _ => 0,
            };
            depth += step;
            i += if step == 0 { 1 } else { 2 };
        }
        self.at += i;
        true
    }

    fn space(&self) -> Option<char> {
        self.rest().chars().next().filter(|c| c.is_whitespace())
    }

    fn blank(&mut self, lines: bool) {
        loop {
            match self.space().filter(|&c| lines || !is_newline(c)) {
                Some(c) => self.at += c.len_utf8(),
                None if !self.comment() => break,
                None => {}
            }
        }
    }

    fn ident(&mut self) -> &str {
        let rest = self.text.get(self.at..).unwrap_or("");
        let len = rest.find(|c| !in_ident(c)).unwrap_or(rest.len());
        self.at += len;
        &rest[..len]
    }

    fn string(&mut self) -> Range<usize> {
        let from = self.at + 1;
        self.at = from;
        while let Some(c) = self.peek() {
            match c {
                b'"' => break,
                b'\\' => self.at += 2,
                _ => self.at += 1,
            }
        }
        let end = self.at.min(self.b.len());
        self.open_string |= end == self.b.len();
        self.at = (end + 1).min(self.b.len());
        from..end
    }

    fn raw(&mut self) {
        let ticks = |b: &[u8]| b.iter().take_while(|&&c| c == b'`').count();
        let open = ticks(&self.b[self.at..]);
        self.at += open;
        if open == 2 {
            return;
        }
        let mut found = 0;
        while found < open {
            match self.peek() {
                Some(b'`') => found += 1,
                Some(_) => found = 0,
                None => {
                    self.unclosed = true;
                    return;
                }
            }
            self.at += 1;
        }
    }

    fn record(&mut self, span: Range<usize>, built: bool) {
        let Some(raw) = self.text.get(span.clone()).filter(|t| t.len() <= MAX_PATH) else {
            return;
        };
        if built || !(raw.is_empty() || raw.contains("://")) {
            let target = unescape(raw);
            self.out.push((span, FileArg { target, built }));
        }
    }

    fn url(&mut self) -> bool {
        let rest = &self.b[self.at..];
        if !rest.starts_with(b"http://") && !rest.starts_with(b"https://") {
            return false;
        }
        let mut open = Vec::new();
        let len = rest.iter().position(|c| match c {
            b'(' | b'[' => {
                open.push(*c);
                false
            }
            b')' => open.pop() != Some(b'('),
            b']' => open.pop() != Some(b'['),
            c => !c.is_ascii_alphanumeric() && !URL.contains(c),
        });
        self.at += len.unwrap_or(rest.len());
        true
    }

    fn markup(&mut self, c: u8) {
        match c {
            b'\\' => self.at += 2,
            b'`' => self.raw(),
            b'$' => self.open(Frame::Math),
            b'[' => self.open(Frame::Bracket),
            b'#' => self.hash(),
            b']' => {
                self.frames.pop();
                self.at += 1;
            }
            b'h' if self.url() => {}
            _ => self.at += 1,
        }
    }

    fn math(&mut self, c: u8) {
        match c {
            b'\\' => self.at += 2,
            b'"' => {
                self.string();
            }
            b'#' => self.hash(),
            b'$' => {
                self.frames.pop();
                self.at += 1;
            }
            _ => self.at += 1,
        }
    }

    fn hash(&mut self) {
        self.at += 1;
        while self.at_ident() {
            let from = self.at;
            let (done, body) = match self.ident() {
                "context" => {
                    self.blank(false);
                    if self.at < self.b.len() {
                        continue;
                    }
                    (false, false)
                }
                "if" | "for" | "while" => (false, true),
                "let" | "set" | "show" | "import" | "include" | "return" => (false, false),
                _ => {
                    self.at = from;
                    self.frames.push(Frame::Chain);
                    return self.word();
                }
            };
            self.frames.push(Frame::Expr { done, body });
            if !body && self.at < self.b.len() {
                self.at = from;
            }
            return;
        }
        let Some(c) = self.peek() else { return };
        if matches!(c, b'(' | b'[' | b'{' | b'"' | b'`' | b'$') || c.is_ascii_digit() {
            self.frames.push(Frame::Chain);
            self.value(c);
        }
    }

    fn value(&mut self, c: u8) {
        match c {
            b'"' => {
                self.string();
            }
            b'`' => self.raw(),
            b'$' => self.open(Frame::Math),
            b'[' => self.open(Frame::Content),
            b'{' => self.open(Frame::Brace),
            b'(' => self.open(Frame::Paren(None)),
            _ => {
                while let Some(c) = self.peek() {
                    let point =
                        c == b'.' && self.b.get(self.at + 1).is_some_and(u8::is_ascii_digit);
                    if !(c.is_ascii_alphanumeric() || c == b'%' || point) {
                        break;
                    }
                    self.at += 1;
                }
            }
        }
    }

    fn field(&mut self) -> bool {
        let field = self.peek() == Some(b'.')
            && self
                .rest()
                .get(1..)
                .is_some_and(|r| r.starts_with(starts_ident));
        if field {
            self.at += 1;
            self.call();
        }
        field
    }

    fn chain(&mut self, c: u8) {
        match c {
            b'(' | b'[' => self.value(c),
            _ if self.field() => {}
            _ => {
                self.frames.pop();
            }
        }
    }

    fn set_expr(&mut self, now: bool) {
        if let Some(Frame::Expr { done, .. }) = self.frames.last_mut() {
            *done = now;
        }
    }

    fn expr(&mut self, c: u8, done: bool, body: bool) {
        let before = self.text.get(..self.at).unwrap_or("");
        let joined = !before.ends_with(char::is_whitespace) && !before.ends_with("*/");
        if let Some(c) = self.space() {
            if is_newline(c) {
                self.frames.pop();
            } else {
                self.at += c.len_utf8();
            }
            return;
        }
        match c {
            b']' | b')' | b'}' => {
                self.frames.pop();
            }
            b';' => {
                self.frames.pop();
                self.at += 1;
            }
            b'(' | b'[' if done && joined => self.value(c),
            b'[' | b'{' if done && body => {
                self.frames.pop();
                self.frames.push(Frame::Body);
                self.value(c);
            }
            b'(' | b'[' | b'{' | b'"' | b'`' | b'$' | b'0'..=b'9' => {
                if done {
                    self.frames.pop();
                } else {
                    self.set_expr(true);
                    self.value(c);
                }
            }
            b'<' if !done && self.label() => self.set_expr(true),
            b'.' if done && self.field() => {}
            b'+' | b'-' | b'*' | b'/' | b'=' | b'!' | b'<' | b'>' | b':' | b',' | b'.' => {
                self.set_expr(false);
                self.at += 1;
            }
            _ if self.at_ident() => {
                let from = self.at;
                match self.ident() {
                    "and" | "or" | "not" | "in" | "as" | "else" => self.set_expr(false),
                    "if" if done && !body => self.set_expr(false),
                    _ if done => {
                        self.at = from;
                        self.frames.pop();
                    }
                    "if" | "for" | "while" => {
                        self.set_expr(true);
                        self.frames.push(Frame::Expr {
                            done: false,
                            body: true,
                        });
                    }
                    "set" | "show" | "context" | "return" => {}
                    "let" => {
                        self.blank(false);
                        let name = !self.ident().is_empty();
                        self.set_expr(name);
                    }
                    word => {
                        let moves_on = !matches!(word, "include" | "import");
                        self.at = from;
                        self.set_expr(moves_on);
                        self.word();
                    }
                }
            }
            _ => self.at += 1,
        }
    }

    fn after_body(&mut self) {
        let from = self.at;
        self.blank(false);
        if self.at_ident() && self.ident() == "else" {
            self.blank(false);
            self.frames.pop();
            match self.peek() {
                Some(c @ (b'[' | b'{')) => self.value(c),
                _ if self.at_ident() && self.ident() == "if" => self.frames.push(Frame::Expr {
                    done: false,
                    body: true,
                }),
                _ => {}
            }
            return;
        }
        self.at = from;
        self.frames.pop();
    }

    fn label(&mut self) -> bool {
        let rest = self.rest().get(1..).unwrap_or("");
        let len = rest.find(|c| !in_ident(c) && c != ':' && c != '.');
        let label = len.filter(|&n| n > 0 && rest[n..].starts_with('>'));
        self.at += label.map_or(0, |n| n + 2);
        label.is_some()
    }

    fn word(&mut self) {
        let from = self.at;
        match self.ident() {
            "include" => self.module(true),
            "import" => self.module(false),
            "let" => {
                self.blank(false);
                self.ident();
            }
            _ => {
                self.at = from;
                self.call();
            }
        }
    }

    fn call(&mut self) {
        let Some(t) = takes(self.ident()) else {
            return;
        };
        if self.rest().starts_with(".with(") {
            self.at += ".with".len();
        }
        if self.peek() == Some(b'(') {
            self.open(Frame::Paren(Some(t)));
        }
    }

    fn module(&mut self, include: bool) {
        self.blank(false);
        match self.peek() {
            Some(b'"') => {
                self.set_expr(true);
                let span = self.string();
                let after = self.at;
                self.blank(false);
                let built = matches!(self.peek(), Some(b'+' | b'.'));
                if self.b.get(span.start) != Some(&b'@') {
                    let known = self.out.len();
                    self.record(span.clone(), built);
                    if !include && !built && self.out.len() > known {
                        self.import(span, after);
                    }
                }
                self.at = after;
            }
            Some(b'(') => {
                self.set_expr(true);
                self.open(Frame::Paren(Some(Takes {
                    path: true,
                    each: false,
                    named: false,
                    built: include,
                    fresh: true,
                })));
            }
            _ if include && self.at_ident() => self.record(self.at..self.at, true),
            _ => {}
        }
    }

    fn import(&mut self, path: Range<usize>, after: usize) {
        let mut alias = after..after;
        if self.at_ident() && self.ident() == "as" {
            self.blank(false);
            self.ident();
            alias.end = self.at;
            self.blank(false);
        }
        if self.peek() != Some(b':') {
            self.imports.push(Import { path, alias });
        }
    }

    fn code(&mut self, c: u8) {
        if let Some(c) = self.space() {
            self.at += c.len_utf8();
            return;
        }
        let frame = self.frames.last().copied();
        if let Some(Frame::Paren(Some(t))) = frame
            && t.fresh
            && self.argument(t, c)
        {
            return;
        }
        match c {
            b'"' | b'`' | b'$' | b'[' | b'{' | b'(' => self.value(c),
            b')' | b'}' | b']' => {
                let closes = matches!(
                    (c, frame),
                    (b')', Some(Frame::Paren(_))) | (b'}', Some(Frame::Brace))
                );
                self.frames.pop();
                self.at += usize::from(closes);
                self.unclosed |= !closes;
            }
            b';' if matches!(frame, Some(Frame::Paren(_))) => {
                self.unclosed = true;
                self.frames.pop();
            }
            b',' => {
                self.fresh(true, None);
                self.at += 1;
            }
            b'.' if self.field() => {}
            _ if self.at_ident() => self.word(),
            _ => self.at += 1,
        }
    }

    fn fresh(&mut self, fresh: bool, path: Option<bool>) {
        if let Some(Frame::Paren(Some(t))) = self.frames.last_mut() {
            t.fresh = fresh;
            t.path = path.unwrap_or(t.path);
        }
    }

    fn argument(&mut self, t: Takes, c: u8) -> bool {
        self.fresh(false, None);
        if self.at_ident() {
            let from = self.at;
            let named = matches!(self.ident(), "theme" | "syntaxes" | "style");
            let end = self.at;
            self.blank(true);
            if self.peek() == Some(b':') {
                self.at += 1;
                self.blank(true);
                if t.named && named {
                    self.path(false);
                }
                return true;
            }
            self.at = from;
            if t.path {
                self.fresh(false, Some(t.each));
                let name = &self.text[from..end];
                let calls =
                    self.b.get(end) == Some(&b'(') && (name == "bytes" || takes(name).is_some());
                if t.built && !calls {
                    self.record(from..from, true);
                }
            }
            return false;
        }
        if !t.path || matches!(c, b')' | b',') {
            return false;
        }
        if c != b'.' {
            self.fresh(false, Some(t.each));
        }
        self.path(t.built)
    }

    fn path(&mut self, built: bool) -> bool {
        match self.peek() {
            Some(b'"') => {
                let span = self.string();
                self.blank(true);
                let plain = matches!(self.peek(), Some(b',' | b')'));
                if plain || built {
                    self.record(span, !plain);
                }
                true
            }
            Some(b'(') => {
                self.open(Frame::Paren(Some(Takes {
                    path: true,
                    each: true,
                    named: false,
                    built,
                    fresh: true,
                })));
                true
            }
            _ => false,
        }
    }
}

fn run(text: &str) -> Scan<'_> {
    let mut s = Scan {
        text,
        b: text.as_bytes(),
        at: 0,
        frames: Vec::new(),
        out: Vec::new(),
        imports: Vec::new(),
        open_string: false,
        unclosed: false,
    };
    while let Some(c) = s.peek() {
        s.step(c);
    }
    s
}

pub fn scan(text: &str) -> Vec<(Range<usize>, FileArg)> {
    run(text).out
}

pub struct Found {
    pub args: Vec<(Range<usize>, FileArg)>,
    pub imports: Vec<Import>,
    pub unclosed: bool,
}

pub fn find(text: &str) -> Found {
    let s = run(text);
    let left = |f: &Frame| {
        matches!(
            f,
            Frame::Content | Frame::Math | Frame::Brace | Frame::Paren(_)
        )
    };
    Found {
        unclosed: s.unclosed || s.open_string || s.frames.iter().any(left),
        args: s.out,
        imports: s.imports,
    }
}

pub struct Import {
    pub path: Range<usize>,
    pub alias: Range<usize>,
}

pub(crate) fn alias_after_rename(alias: &str, old: &str, new: &str) -> String {
    let stem = |p: &str| {
        Path::new(p)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
    };
    let (old, new) = (stem(old).unwrap_or_default(), stem(new).unwrap_or_default());
    let name = alias.trim_start().trim_start_matches("as").trim();
    if name.is_empty() && old != new && is_ident(&old) {
        format!(" as {old}")
    } else if name == new && old != new {
        String::new()
    } else {
        alias.to_string()
    }
}

pub fn placed(text: &str, at: Range<usize>, calls: &str, count: usize) -> String {
    let (before, after) = (
        text.get(..at.start).unwrap_or(""),
        text.get(at.end..).unwrap_or(""),
    );
    let place = run(before);
    if place.open_string {
        let paths = scan(calls);
        let paths: Vec<_> = paths.iter().map(|(span, _)| &calls[span.clone()]).collect();
        return paths.join(", ");
    }
    let in_code = match place.frames.last() {
        Some(Frame::Brace | Frame::Paren(_)) => true,
        Some(Frame::Expr { done, .. }) => !done,
        _ => false,
    };
    if in_code && count > 1 {
        return format!("[{calls}]");
    }
    if in_code {
        let call = calls.strip_prefix('#').unwrap_or(calls);
        return call.strip_suffix(';').unwrap_or(call).to_string();
    }
    let word = before.rsplit(char::is_whitespace).next().unwrap_or("");
    let gap = match place.frames.last() {
        Some(Frame::Expr {
            done: true,
            body: false,
        }) => ";",
        _ if word.contains("://") => " ",
        _ => "",
    };
    let end = calls.ends_with(')') && after.starts_with(['(', '[', '.', ';']);
    format!("{gap}{calls}{}", if end { ";" } else { "" })
}

fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find('\\') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let Some(c) = rest.chars().next() else {
            out.push('\\');
            break;
        };
        rest = &rest[c.len_utf8()..];
        match c {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'u' if rest.starts_with('{') => {
                let hex = rest[1..].find(|c: char| !c.is_ascii_hexdigit());
                let end = hex.map_or(rest.len(), |n| n + 1);
                let code = u32::from_str_radix(&rest[1..end], 16).ok();
                let after = rest[end..].strip_prefix('}').unwrap_or(&rest[end..]);
                match code.and_then(char::from_u32) {
                    Some(c) => out.push(c),
                    None => out.extend(["\\u", &rest[..rest.len() - after.len()]]),
                }
                rest = after;
            }
            '\\' | '"' => out.push(c),
            c => out.extend(['\\', c]),
        }
    }
    out.push_str(rest);
    out
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '"' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

pub fn reaches(file: &Path, note: &Path, roots: &[PathBuf]) -> bool {
    let of_note = roots.iter().filter(|r| note.starts_with(r));
    of_note
        .max_by_key(|r| r.components().count())
        .map(PathBuf::as_path)
        .or(note.parent())
        .is_some_and(|root| file.starts_with(root))
}

pub fn reference(file: &Path, note: &Path, roots: &[PathBuf]) -> String {
    let dir = note.parent().filter(|_| reaches(file, note, roots));
    let Some(rel) = dir.and_then(|dir| rel_path(dir, file)) else {
        return original(file);
    };
    let rel = escape(&rel);
    let ext = file.extension().unwrap_or_default().to_string_lossy();
    match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "pdf" => format!("#image(\"{rel}\")"),
        "typ" => format!("#include \"{rel}\";"),
        _ => link(&rel, file),
    }
}

pub fn original(file: &Path) -> String {
    link(&escape(&file.to_string_lossy().replace('\\', "/")), file)
}

fn link(target: &str, file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    format!("#link(\"{target}\", \"{}\")", escape(&name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Vec<String> {
        let of = |a: &FileArg| (!a.built).then(|| a.target.clone());
        scan(text).iter().filter_map(|(_, a)| of(a)).collect()
    }

    fn built(text: &str) -> Vec<String> {
        let of = |a: &FileArg| a.built.then(|| a.target.clone());
        scan(text).iter().filter_map(|(_, a)| of(a)).collect()
    }

    #[test]
    fn every_kind_of_file_argument_is_found() {
        let t = r##"#import "lib.typ": *
#include "ch/a.typ"
+ item
#figure(image("img/a.png", width: 50%), caption: [B #image("b.svg")])
#let data = csv("d.csv").map(r => json("e.json"))
#image(width: 3cm, "c.png")
#{ include "f.typ"; if true { read("g.txt") } }
#set bibliography(style: "own.csl")
#bibliography(("x.bib", "y.yaml"), style: "z.csl")
#raw("not.txt", theme: "t.tmTheme", syntaxes: ("s.sublime-syntax",))
$ x #image("h.png") $
#link("notes/k.md")[k] #pdf.attach("l.csv") #std.image("/m.png")
"##;
        assert_eq!(
            plain(t),
            [
                "lib.typ",
                "ch/a.typ",
                "img/a.png",
                "b.svg",
                "d.csv",
                "e.json",
                "c.png",
                "f.typ",
                "g.txt",
                "own.csl",
                "x.bib",
                "y.yaml",
                "z.csl",
                "t.tmTheme",
                "s.sublime-syntax",
                "h.png",
                "notes/k.md",
                "l.csv",
                "/m.png",
            ]
        );
        assert!(built(t).is_empty(), "{:?}", built(t));
        for (span, arg) in scan(t) {
            assert_eq!(t[span], arg.target);
        }
    }

    #[test]
    fn text_comments_raw_and_packages_name_no_file() {
        let t = r##"He said "hi #emph[x] and image("a.png")
// #image("b.png")
/* /* #image("c.png") */ #image("d.png") */
`#image("e.png")` ```typ
#image("f.png") ``` \#image("g.png")
#import "@preview/x:0.1.0": y
#let image(path) = path
#text("h.png") #"#image(\"i.png\")"
https://x.org/#image("j.png") #image("k.png")
"##;
        assert_eq!(plain(t), ["k.png"]);
        assert!(built(t).is_empty(), "{:?}", built(t));
    }

    #[test]
    fn paths_put_together_at_run_time_are_told_apart() {
        let t = r##"#image("figs/" + n + ".png")
#include "ch/" + n
#image(name)
#image(read("a.png", encoding: none)) #json(bytes("{}"))
#link("https://x.org/" + n) #link(target)
"##;
        assert_eq!(built(t), ["figs/", "ch/", ""]);
        assert_eq!(plain(t), ["a.png"]);
    }

    #[test]
    fn escapes_survive_both_ways() {
        let name = "a \"b\" \\ ü\n.png";
        let t = format!("#image(\"{}\")", escape(name));
        assert_eq!(plain(&t), [name]);
        assert_eq!(plain(r#"#image("\u{e4}.png")"#), ["ä.png"]);
        for (raw, name) in [
            (r"a\b.png", r"a\b.png"),
            (r"a\", r"a\"),
            (r"\u{110000}.png", r"\u{110000}.png"),
            (r"\u{e4.png", "\u{e4}.png"),
        ] {
            assert_eq!(unescape(raw), name);
        }
    }

    #[test]
    fn a_blank_from_pasted_text_is_a_blank() {
        for t in [
            "#include\u{a0}\"k.png\"",
            "#import\u{a0}\"k.png\"\u{a0}as\u{a0}x",
            "#image(\u{a0}\"k.png\")",
            "#image(\"k.png\"\u{a0})",
            "#context\u{a0}image(\"k.png\")",
            "// c\u{2028}#image(\"k.png\")",
            "#let x = 1\u{2029}image(\"a.png\") #image(\"k.png\")",
        ] {
            assert_eq!(plain(t), ["k.png"], "{t:?}");
            assert!(built(t).is_empty(), "{t:?}");
        }
        assert_eq!(alias_after_rename("", "_.typ", "a.typ"), "");
        assert_eq!(alias_after_rename("", "_a.typ", "a.typ"), " as _a");
    }

    #[test]
    fn text_behind_a_body_is_prose() {
        for t in [
            "#if draft [Draft] The call image(\"a.png\") is shown.\n#image(\"k.png\")",
            "#context { x } read(\"a.png\") #image(\"k.png\")",
            "#if draft [Draft] a 5\" pipe\n#image(\"k.png\")",
            "#for x in y {x} (see\nimage(\"a.png\") #image(\"k.png\")",
            "$ x #if b [y] $\nHe said \"hi\n#image(\"k.png\")",
            "#{ let x = (1, 2 } image(\"a.png\") #image(\"k.png\")",
        ] {
            assert_eq!(plain(t), ["k.png"], "{t}");
        }
    }

    #[test]
    fn a_call_fits_the_place_it_is_put_in() {
        let put = |t: &str, calls: &str, n: usize| {
            let at = t.find('|').expect("place");
            placed(&t.replace('|', ""), at..at, calls, n)
        };
        let (img, inc) = ("#image(\"a.png\")", "#include \"a.typ\";");
        assert_eq!(put("Some |text", img, 1), img);
        assert_eq!(put("Some |(text)", img, 1), format!("{img};"));
        assert_eq!(put("https://x.org|", img, 1), format!(" {img}"));
        assert_eq!(put("#figure(|)", img, 1), "image(\"a.png\")");
        assert_eq!(put("#figure([|])", img, 1), img);
        assert_eq!(put("#let x = |", img, 1), "image(\"a.png\")");
        assert_eq!(put("#{ x\n| }", inc, 1), "include \"a.typ\"");
        assert_eq!(put("#x|", inc, 1), inc);
        assert_eq!(put("#image(\"|\")", img, 1), "a.png");
        assert_eq!(put("#let x = 1|", img, 1), format!(";{img}"));
        assert_eq!(put("#set text(red) |", inc, 1), format!(";{inc}"));
        let two = format!("{inc} {img}");
        assert_eq!(put("#figure(|)", &two, 2), format!("[{two}]"));
    }

    #[test]
    fn hostile_text_neither_hangs_nor_panics() {
        let started = std::time::Instant::now();
        for piece in [
            "#image(",
            "[",
            "#{",
            "#image((",
            "/*",
            "`",
            "\"",
            "\\",
            "#let ",
            "$#",
            "#image(\"\\",
            "#a.",
            "#raw(theme:",
            "ü#ü(",
            "#image(a ",
            "#include (",
            "#if ",
            "#if a [",
            "#if a {} else ",
            "#context ",
            "https://(",
            "#if a {}/**/",
            "}",
        ] {
            let t = piece.repeat(200_000);
            let _ = scan(&t);
            let _ = scan(&format!("#image({t}"));
        }
        assert!(started.elapsed().as_secs() < 60);
    }

    #[test]
    fn a_reference_fits_the_kind_of_the_file() {
        let note = Path::new("/w/n/a.typ");
        let roots = [PathBuf::from("/w"), PathBuf::from("/v")];
        let of = |f: &str| reference(Path::new(f), note, &roots);
        assert_eq!(of("/w/n/assets/a b.png"), "#image(\"assets/a b.png\")");
        assert_eq!(of("/w/ch.typ"), "#include \"../ch.typ\";");
        assert_eq!(of("/w/x.md"), "#link(\"../x.md\", \"x.md\")");
        assert_eq!(of("/v/a.png"), "#link(\"/v/a.png\", \"a.png\")");
    }
}
