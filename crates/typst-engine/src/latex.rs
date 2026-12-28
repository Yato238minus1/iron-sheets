use rustc_hash::FxHashMap;
use std::fmt::Write as _;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization as _;

pub fn latex_to_typst(src: &str) -> Result<String, String> {
    let mut p = Parser {
        s: src.as_bytes(),
        src,
        i: 0,
        depth: 0,
    };
    let toks = p.seq(&End::Eof)?;
    Ok(join(&toks))
}

const MAX_DEPTH: u32 = 64;

struct Parser<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
    depth: u32,
}

#[derive(PartialEq)]
enum End {
    Eof,
    Brace,
    Right,
    Env,
    Bracket,
}

struct Atom {
    text: String,
    brace: Option<(&'static str, String)>,
}

impl Atom {
    fn new(text: String) -> Self {
        Atom { text, brace: None }
    }
    fn finish(self) -> String {
        match self.brace {
            Some((f, body)) => format!("{f}({body})"),
            None => self.text,
        }
    }
}

enum Tok {
    Eof,
    Cmd(usize, usize),
    Char(char),
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Tok {
        self.skip_ws();
        let Some(&c) = self.s.get(self.i) else {
            return Tok::Eof;
        };
        if c == b'\\' {
            let st = self.i + 1;
            let mut e = st;
            while e < self.s.len() && self.s[e].is_ascii_alphabetic() {
                e += 1;
            }
            if e == st {
                if let Some(ch) = self.src[st.min(self.src.len())..].chars().next() {
                    e = st + ch.len_utf8();
                }
            }
            return Tok::Cmd(st, e);
        }
        match self.src[self.i..].chars().next() {
            Some(ch) => Tok::Char(ch),
            None => Tok::Eof,
        }
    }

    fn cmd_name(&self, st: usize, e: usize) -> &'a str {
        &self.src[st..e]
    }

    fn seq(&mut self, end: &End) -> Result<Vec<String>, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("LaTeX formula is nested too deeply".into());
        }
        let mut out: Vec<String> = Vec::new();
        loop {
            match self.peek() {
                Tok::Eof => {
                    self.depth -= 1;
                    return match end {
                        End::Eof => Ok(out),
                        End::Brace => Err("missing `}`".into()),
                        End::Right => Err("`\\left` without `\\right`".into()),
                        End::Env => Err("`\\begin` without `\\end`".into()),
                        End::Bracket => Err("missing `]`".into()),
                    };
                }
                Tok::Char('}') => {
                    if *end == End::Brace {
                        self.i += 1;
                        self.depth -= 1;
                        return Ok(out);
                    }
                    return Err("unmatched `}`".into());
                }
                Tok::Char(']') if *end == End::Bracket => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(out);
                }
                Tok::Cmd(st, e) => {
                    let name = self.cmd_name(st, e);
                    if name == "right" {
                        if *end == End::Right {
                            self.i = e;
                            self.depth -= 1;
                            return Ok(out);
                        }
                        return Err("`\\right` without `\\left`".into());
                    }
                    if name == "end" {
                        if *end == End::Env {
                            self.depth -= 1;
                            return Ok(out);
                        }
                        return Err("`\\end` without `\\begin`".into());
                    }
                }
                _ => {}
            }
            self.item(&mut out)?;
        }
    }

    fn item(&mut self, out: &mut Vec<String>) -> Result<(), String> {
        match self.peek() {
            Tok::Char('&') => {
                self.i += 1;
                out.push("&".into());
                return Ok(());
            }
            Tok::Char('\'') => {
                self.i += 1;
                match out.last_mut().filter(|l| !l.starts_with(COLOR)) {
                    Some(last) => last.push('\''),
                    None => out.push("'".into()),
                }
                return Ok(());
            }
            Tok::Cmd(st, e) if self.cmd_name(st, e) == "color" => {
                self.i = e;
                let color = self.color()?;
                out.push(format!("{COLOR}{}", color.unwrap_or_default()));
                return Ok(());
            }
            Tok::Cmd(st, e) if self.cmd_name(st, e) == "\\" => {
                self.i = e;
                self.skip_ws();
                if self.s.get(self.i) == Some(&b'[')
                    && let Some(p) = self.src[self.i..].find(']')
                {
                    self.i += p + 1;
                }
                out.push("\\".into());
                return Ok(());
            }
            Tok::Char('^' | '_') => {
                let mut a = Atom::new(String::new());
                self.scripts(&mut a, out)?;
                return Ok(());
            }
            _ => {}
        }
        let mut atom = self.atom()?;
        let Some(atom_ready) = atom.take() else {
            return Ok(());
        };
        let mut a = atom_ready;
        self.scripts(&mut a, out)
    }

    fn scripts(&mut self, a: &mut Atom, out: &mut Vec<String>) -> Result<(), String> {
        let mut sub: Option<String> = None;
        let mut sup: Option<String> = None;
        loop {
            match self.peek() {
                Tok::Char(c @ ('^' | '_')) => {
                    self.i += 1;
                    let arg = self.arg()?;
                    let slot = if c == '^' { &mut sup } else { &mut sub };
                    if slot.is_some() {
                        return Err("double script".into());
                    }
                    *slot = Some(arg);
                }
                Tok::Cmd(st, e) if matches!(self.cmd_name(st, e), "limits" | "nolimits") => {
                    let no = self.cmd_name(st, e) == "nolimits";
                    self.i = e;
                    let base = std::mem::take(&mut a.text);
                    a.text = format!("{}({base})", if no { "scripts" } else { "limits" });
                }
                _ => break,
            }
        }
        if let Some((f, body)) = a.brace.take() {
            let label = if f == "underbrace" {
                sub.take()
            } else {
                sup.take()
            };
            a.text = match label {
                Some(l) => format!("{f}({body}, {l})"),
                None => format!("{f}({body})"),
            };
        }
        let mut s = std::mem::take(&mut a.text);
        if let Some(b) = sub {
            let _ = write!(s, "_({b})");
        }
        if let Some(p) = sup {
            let _ = write!(s, "^({p})");
        }
        out.push(s);
        Ok(())
    }

    fn arg(&mut self) -> Result<String, String> {
        match self.peek() {
            Tok::Eof => Err("missing argument".into()),
            Tok::Char('{') => {
                self.i += 1;
                Ok(join(&self.seq(&End::Brace)?))
            }
            Tok::Char('}') => Err("missing argument".into()),
            Tok::Char(c) if c.is_ascii_digit() => {
                self.i += 1;
                Ok(c.to_string())
            }
            _ => {
                let mut v = Vec::new();
                match self.atom()? {
                    Some(a) => v.push(a.finish()),
                    None => return Err("missing argument".into()),
                }
                Ok(v.join(" "))
            }
        }
    }

    fn opt_arg(&mut self) -> Result<Option<String>, String> {
        self.skip_ws();
        if self.s.get(self.i) == Some(&b'[') {
            self.i += 1;
            return Ok(Some(join(&self.seq(&End::Bracket)?)));
        }
        Ok(None)
    }

    fn raw_group(&mut self) -> Result<&'a str, String> {
        self.skip_ws();
        if self.s.get(self.i) != Some(&b'{') {
            return Err("expected `{`".into());
        }
        let st = self.i + 1;
        let mut depth = 1usize;
        let mut k = st;
        while k < self.s.len() {
            match self.s[k] {
                b'\\' => k += 1,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        self.i = k + 1;
                        return Ok(&self.src[st..k]);
                    }
                }
                _ => {}
            }
            k += 1;
        }
        Err("missing `}`".into())
    }

    fn atom(&mut self) -> Result<Option<Atom>, String> {
        self.depth += 1;
        let r = if self.depth > MAX_DEPTH {
            Err("LaTeX formula is nested too deeply".to_string())
        } else {
            self.atom_inner()
        };
        self.depth -= 1;
        r
    }

    fn atom_inner(&mut self) -> Result<Option<Atom>, String> {
        match self.peek() {
            Tok::Eof => Err("unexpected end of formula".into()),
            Tok::Char(c) => {
                self.i += c.len_utf8();
                self.char_atom(c).map(|t| Some(Atom::new(t)))
            }
            Tok::Cmd(st, e) => {
                let name = self.cmd_name(st, e);
                self.i = e;
                self.command(name)
            }
        }
    }

    fn char_atom(&mut self, c: char) -> Result<String, String> {
        Ok(match c {
            '{' => join(&self.seq(&End::Brace)?),
            c if c.is_ascii_digit() => {
                let mut s = String::from(c);
                while let Some(&d) = self.s.get(self.i) {
                    if d.is_ascii_digit() {
                        s.push(d as char);
                        self.i += 1;
                    } else if d == b'.' && self.s.get(self.i + 1).is_some_and(u8::is_ascii_digit) {
                        s.push('.');
                        self.i += 1;
                    } else {
                        break;
                    }
                }
                s
            }
            c if c.is_ascii_alphabetic() => c.to_string(),
            '+' | '-' | '=' | '<' | '>' | '!' | '?' | '*' | '@' => match c {
                '*' => "ast".into(),
                '-' => "minus".into(),
                _ => c.to_string(),
            },
            '(' => "paren.l".into(),
            ')' => "paren.r".into(),
            '[' => "bracket.l".into(),
            ']' => "bracket.r".into(),
            '|' => "bar.v".into(),
            ',' => "comma".into(),
            ';' => "semi".into(),
            ':' => "colon".into(),
            '.' => "dot.basic".into(),
            '/' => "\\/".into(),
            '~' => "space.nobreak".into(),
            '#' => "\\#".into(),
            '$' => "dollar".into(),
            '%' => "percent".into(),
            '"' => "\"\\\"\"".into(),
            '`' => "\\`".into(),
            '&' => "&".into(),
            '^' | '_' => return Err(format!("misplaced `{c}`")),
            c if (c as u32) >= 0x80 => c.to_string(),
            c => return Err(format!("unsupported character `{c}` in LaTeX formula")),
        })
    }

    fn command(&mut self, name: &str) -> Result<Option<Atom>, String> {
        let simple = |s: &str| Ok(Some(Atom::new(s.to_string())));
        if let Some(t) = symbol(name) {
            return simple(t);
        }
        match name {
            "displaystyle" | "textstyle" | "scriptstyle" | "scriptscriptstyle" | "relax"
            | "protect" => Ok(None),
            "bigl" | "bigr" | "Bigl" | "Bigr" | "biggl" | "biggr" | "Biggl" | "Biggr" | "big"
            | "Big" | "bigg" | "Bigg" => self.delim_atom(),
            "," | "thinspace" => simple("thin"),
            ":" | "medspace" | " " => simple("med"),
            ";" | "thickspace" => simple("thick"),
            "!" => simple("#h(-0.17em)"),
            "quad" => simple("quad"),
            "qquad" => simple("wide"),
            "\\" => simple("\\"),
            "{" => simple("brace.l"),
            "}" => simple("brace.r"),
            "|" => simple("bar.v.double"),
            "#" => simple("\\#"),
            "$" => simple("dollar"),
            "%" => simple("percent"),
            "&" => simple("\\&"),
            "_" => simple("\\_"),
            "/" => Ok(None),
            "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" | "dbinom" | "tbinom" => self.frac(name),
            "not" => {
                let a = self.arg()?;
                Ok(Some(Atom::new(negated(&a))))
            }
            "xrightarrow" | "xleftarrow" => self.xarrow(name == "xrightarrow"),
            "hspace" => self.hspace(),
            "substack" => Ok(Some(Atom::new(self.arg()?))),
            "matrix" | "pmatrix" | "bmatrix" | "Bmatrix" | "vmatrix" | "Vmatrix" | "cases" => {
                self.plain_matrix(name)
            }
            "cr" => simple("\\"),
            "sqrt" => self.sqrt(),
            "overline" | "bar" | "widebar" => self.wrap1("overline"),
            "underline" => self.wrap1("underline"),
            "hat" | "widehat" => self.wrap1("hat"),
            "tilde" | "widetilde" => self.wrap1("tilde"),
            "vec" | "overrightarrow" => self.wrap1("arrow"),
            "dot" => self.wrap1("dot"),
            "ddot" => self.wrap1("dot.double"),
            "dddot" => self.wrap1("dot.triple"),
            "acute" => self.wrap1("acute"),
            "grave" => self.wrap1("grave"),
            "breve" => self.wrap1("breve"),
            "check" => self.wrap1("caron"),
            "cancel" => self.wrap1("cancel"),
            "bcancel" => {
                let a = self.arg()?;
                Ok(Some(Atom::new(format!("cancel({a}, inverted: #true)"))))
            }
            "sout" => {
                let a = self.arg()?;
                Ok(Some(Atom::new(format!("cancel({a}, angle: #90deg)"))))
            }
            "mathring" => self.wrap1("circle"),
            "overleftarrow" => self.wrap1("arrow.l"),
            "overleftrightarrow" => self.wrap1("arrow.l.r"),
            "phantom" => {
                let a = self.arg()?;
                Ok(Some(Atom::new(format!("#hide(${a}$)"))))
            }
            "hphantom" => {
                let a = self.arg()?;
                Ok(Some(Atom::new(format!(
                    "class(\"unary\", #context box(width: measure(${a}$).width))"
                ))))
            }
            "vphantom" => {
                let a = self.arg()?;
                Ok(Some(Atom::new(format!(
                    "class(\"unary\", #box(width: 0pt, hide(${a}$)))"
                ))))
            }
            "mathstrut" => simple("#hide($paren.l$)"),
            "mathbb" | "Bbb" => self.wrap_font("bb"),
            "mathbf" | "boldsymbol" | "bm" | "pmb" => self.wrap_font("bold"),
            "mathcal" | "mathscr" => self.wrap_font("cal"),
            "mathfrak" => self.wrap_font("frak"),
            "mathsf" => self.wrap_font("sans"),
            "mathtt" => self.wrap_font("mono"),
            "mathit" => self.wrap_font("italic"),
            "mathrm" | "rm" | "operatorname" | "mathop" => self.upright(name),
            "text" | "textrm" | "mbox" | "hbox" | "textnormal" => {
                let raw = self.raw_group()?;
                Ok(Some(Atom::new(quote(raw))))
            }
            "textbf" => {
                let raw = self.raw_group()?;
                Ok(Some(Atom::new(format!("bold({})", quote(raw)))))
            }
            "textit" | "emph" => {
                let raw = self.raw_group()?;
                Ok(Some(Atom::new(format!("italic({})", quote(raw)))))
            }
            "underbrace" | "overbrace" => {
                let body = self.arg()?;
                let f = if name == "underbrace" {
                    "underbrace"
                } else {
                    "overbrace"
                };
                Ok(Some(Atom {
                    text: String::new(),
                    brace: Some((f, body)),
                }))
            }
            "left" => self.left_right(),
            "middle" => {
                let d = self.delim()?;
                Ok(Some(Atom::new(format!("mid({d})"))))
            }
            "begin" => self.environment(),
            "color" | "textcolor" => {
                let color = self.color()?;
                if name == "color" {
                    return Ok(None);
                }
                let a = self.arg()?;
                Ok(Some(Atom::new(match color {
                    Some(c) => colored(&c, &a),
                    None => a,
                })))
            }
            "boxed" => {
                let a = self.arg()?;
                Ok(Some(Atom::new(format!(
                    "#box(stroke: 0.5pt, inset: 3pt, $ {a} $)"
                ))))
            }
            "stackrel" | "overset" => {
                let (a, b) = (self.arg()?, self.arg()?);
                Ok(Some(Atom::new(format!("limits(attach({b}, t: {a}))"))))
            }
            "underset" => {
                let (a, b) = (self.arg()?, self.arg()?);
                Ok(Some(Atom::new(format!("limits(attach({b}, b: {a}))"))))
            }
            "pmod" => {
                let a = self.arg()?;
                Ok(Some(Atom::new(format!(
                    "quad paren.l \"mod\" med {a} paren.r"
                ))))
            }
            "bmod" => simple("\"mod\""),
            "mod" => simple("quad \"mod\""),
            "label" | "tag" | "nonumber" | "notag" => {
                if name != "nonumber" && name != "notag" {
                    let _ = self.raw_group()?;
                }
                Ok(None)
            }
            _ => match crate_symbol(name) {
                Some(t) => simple(t),
                None => Err(format!("unsupported LaTeX command `\\{name}`")),
            },
        }
    }

    fn frac(&mut self, name: &str) -> Result<Option<Atom>, String> {
        let (a, b) = (self.arg()?, self.arg()?);
        let f = if name.ends_with("frac") {
            "frac"
        } else {
            "binom"
        };
        Ok(Some(Atom::new(match name.as_bytes()[0] {
            b'd' | b'c' => format!("display({f}({a}, {b}))"),
            b't' => format!("inline({f}({a}, {b}))"),
            _ => format!("{f}({a}, {b})"),
        })))
    }

    fn xarrow(&mut self, right: bool) -> Result<Option<Atom>, String> {
        let below = self.opt_arg()?;
        let above = self.arg()?;
        let mut t = format!(
            "stretch({}, size: #(100% + 0.8em))",
            if right { "->" } else { "<-" }
        );
        for (k, v) in [("_", below.unwrap_or_default()), ("^", above)] {
            if !v.trim().is_empty() {
                let _ = write!(t, "{k}({v})");
            }
        }
        Ok(Some(Atom::new(t)))
    }

    fn hspace(&mut self) -> Result<Option<Atom>, String> {
        if self.s.get(self.i) == Some(&b'*') {
            self.i += 1;
        }
        let raw = self.raw_group()?;
        Ok(Some(Atom::new(format!("#h({})", length(raw)?))))
    }

    fn plain_matrix(&mut self, name: &str) -> Result<Option<Atom>, String> {
        self.skip_ws();
        if self.s.get(self.i) != Some(&b'{') {
            return Err(format!("expected `{{` after `\\{name}`"));
        }
        self.i += 1;
        self.grid(name, true)
    }

    fn sqrt(&mut self) -> Result<Option<Atom>, String> {
        let n = self.opt_arg()?;
        let a = self.arg()?;
        Ok(Some(Atom::new(match n {
            Some(n) => format!("root({n}, {a})"),
            None => format!("sqrt({a})"),
        })))
    }

    fn color(&mut self) -> Result<Option<String>, String> {
        self.skip_ws();
        let mut model = "";
        if self.s.get(self.i) == Some(&b'[')
            && let Some(p) = self.src[self.i..].find(']')
        {
            model = &self.src[self.i + 1..self.i + p];
            self.i += p + 1;
        }
        let value = self.raw_group()?.trim();
        if model.is_empty()
            && value == "black"
            && self.src.matches("color").count() > self.src.matches("black").count()
        {
            return Ok(Some("black".into()));
        }
        Ok(typst_color(model.trim(), value))
    }

    fn upright(&mut self, name: &str) -> Result<Option<Atom>, String> {
        let star = name == "operatorname" && self.s.get(self.i) == Some(&b'*');
        if star {
            self.i += 1;
        }
        let g = self.arg_text_or_math()?;
        if name == "operatorname" || name == "mathop" {
            let q = quote_if_word(&g);
            return Ok(Some(Atom::new(if star {
                format!("op({q}, limits: #true)")
            } else {
                format!("op({q})")
            })));
        }
        Ok(Some(Atom::new(format!("upright({})", quote_if_word(&g)))))
    }

    fn left_right(&mut self) -> Result<Option<Atom>, String> {
        let open = self.delim()?;
        let body = join(&self.seq(&End::Right)?);
        let close = self.delim()?;
        let mut parts: Vec<String> = Vec::new();
        if !open.is_empty() {
            parts.push(open);
        }
        parts.push(body);
        if !close.is_empty() {
            parts.push(close);
        }
        Ok(Some(Atom::new(format!("lr({})", parts.join(" ")))))
    }

    fn wrap1(&mut self, f: &str) -> Result<Option<Atom>, String> {
        let a = self.arg()?;
        Ok(Some(Atom::new(format!("{f}({a})"))))
    }

    fn wrap_font(&mut self, f: &str) -> Result<Option<Atom>, String> {
        let a = self.arg()?;
        Ok(Some(Atom::new(format!("{f}({a})"))))
    }

    fn arg_text_or_math(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.s.get(self.i) == Some(&b'{') {
            let save = self.i;
            let raw = self.raw_group()?;
            if !raw.is_empty() && raw.bytes().all(|c| c.is_ascii_alphabetic()) {
                return Ok(raw.to_string());
            }
            self.i = save;
        }
        self.arg()
    }

    fn delim(&mut self) -> Result<String, String> {
        match self.peek() {
            Tok::Eof => Err("missing delimiter".into()),
            Tok::Char(c) => {
                self.i += c.len_utf8();
                Ok(match c {
                    '(' => "paren.l".into(),
                    ')' => "paren.r".into(),
                    '[' => "bracket.l".into(),
                    ']' => "bracket.r".into(),
                    '|' => "bar.v".into(),
                    '/' => "\\/".into(),
                    '<' => "chevron.l".into(),
                    '>' => "chevron.r".into(),
                    '.' => String::new(),
                    _ => return Err(format!("unsupported delimiter `{c}`")),
                })
            }
            Tok::Cmd(st, e) => {
                let n = self.cmd_name(st, e);
                self.i = e;
                Ok(match n {
                    "{" | "lbrace" => "brace.l".into(),
                    "}" | "rbrace" => "brace.r".into(),
                    "|" | "Vert" | "lVert" | "rVert" => "bar.v.double".into(),
                    "vert" | "lvert" | "rvert" => "bar.v".into(),
                    "langle" => "chevron.l".into(),
                    "rangle" => "chevron.r".into(),
                    "lfloor" => "floor.l".into(),
                    "rfloor" => "floor.r".into(),
                    "lceil" => "ceil.l".into(),
                    "rceil" => "ceil.r".into(),
                    "backslash" => "backslash".into(),
                    "uparrow" => "arrow.t".into(),
                    "downarrow" => "arrow.b".into(),
                    _ => return Err(format!("unsupported delimiter `\\{n}`")),
                })
            }
        }
    }

    fn delim_atom(&mut self) -> Result<Option<Atom>, String> {
        let d = self.delim()?;
        Ok(Some(Atom::new(d.trim().to_string())))
    }

    fn environment(&mut self) -> Result<Option<Atom>, String> {
        let env = self.raw_group()?.trim().to_string();
        self.grid(&env, false)
    }

    fn grid(&mut self, env: &str, brace: bool) -> Result<Option<Atom>, String> {
        let base = env.trim_end_matches('*');
        let matrix_delim = match base {
            "matrix" | "smallmatrix" | "array" => Some("#none"),
            "pmatrix" => Some("\"(\""),
            "bmatrix" => Some("\"[\""),
            "Bmatrix" => Some("\"{\""),
            "vmatrix" => Some("\"|\""),
            "Vmatrix" => Some("\"‖\""),
            _ => None,
        };
        let is_cases = matches!(base, "cases" | "dcases" | "rcases");
        let is_aligned = matches!(
            base,
            "aligned"
                | "align"
                | "alignat"
                | "split"
                | "gathered"
                | "gather"
                | "eqnarray"
                | "equation"
                | "multline"
                | "flalign"
        );
        if matrix_delim.is_none() && !is_cases && !is_aligned {
            return Err(format!("unsupported LaTeX environment `{env}`"));
        }
        if base == "array" || base == "alignat" {
            let _ = self.raw_group()?;
        }
        let mut rows: Vec<Vec<Vec<String>>> = vec![vec![Vec::new()]];
        let mut gaps = Vec::new();
        loop {
            match self.peek() {
                Tok::Eof if brace => return Err("missing `}`".into()),
                Tok::Eof => return Err(format!("missing `\\end{{{env}}}`")),
                Tok::Char('}') if brace => {
                    self.i += 1;
                    break;
                }
                Tok::Cmd(st, e) if !brace && self.cmd_name(st, e) == "end" => {
                    self.i = e;
                    let closing = self.raw_group()?.trim().to_string();
                    if closing != env {
                        return Err(format!("`\\begin{{{env}}}` closed by `\\end{{{closing}}}`"));
                    }
                    break;
                }
                Tok::Cmd(st, e) if matches!(self.cmd_name(st, e), "\\" | "cr") => {
                    let cr = self.cmd_name(st, e) == "cr";
                    self.i = e;
                    self.skip_ws();
                    if !cr
                        && self.s.get(self.i) == Some(&b'[')
                        && let Some(p) = self.src[self.i..].find(']')
                    {
                        let gap = length(&self.src[self.i + 1..self.i + p]);
                        gaps.extend(gap.map(|g| (rows.len(), g)));
                        self.i += p + 1;
                    }
                    rows.push(vec![Vec::new()]);
                }
                Tok::Char('&') => {
                    self.i += 1;
                    if let Some(r) = rows.last_mut() {
                        r.push(Vec::new());
                    }
                }
                Tok::Cmd(st, e)
                    if matches!(
                        self.cmd_name(st, e),
                        "hline" | "toprule" | "midrule" | "bottomrule"
                    ) =>
                {
                    self.i = e;
                }
                _ => {
                    self.depth += 1;
                    if self.depth > MAX_DEPTH {
                        return Err("LaTeX formula is nested too deeply".into());
                    }
                    let mut tmp = Vec::new();
                    let r = self.item(&mut tmp);
                    self.depth -= 1;
                    r?;
                    if let Some(cell) = rows.last_mut().and_then(|r| r.last_mut()) {
                        cell.extend(tmp);
                    }
                }
            }
        }
        if rows.len() > 1 && rows.last().is_some_and(|r| r.len() == 1 && r[0].is_empty()) {
            rows.pop();
        }
        let gap = gaps.into_iter().find(|(row, _)| *row < rows.len());
        let cell = |c: &Vec<String>| join(c);
        let gap_arg = |name: &str| {
            gap.as_ref()
                .map_or_else(String::new, |(_, g)| format!("{name}: #(0.2em + {g}), "))
        };
        let text = if let Some(delim) = matrix_delim {
            let body: Vec<String> = rows
                .iter()
                .map(|r| r.iter().map(cell).collect::<Vec<_>>().join(", "))
                .collect();
            format!(
                "mat(delim: {delim}, {}{})",
                gap_arg("row-gap"),
                body.join("; ")
            )
        } else if is_cases {
            let body: Vec<String> = rows
                .iter()
                .map(|r| r.iter().map(cell).collect::<Vec<_>>().join(" quad "))
                .collect();
            let reverse = if base == "rcases" {
                "reverse: #true, "
            } else {
                ""
            };
            format!("cases({reverse}{}{})", gap_arg("gap"), body.join(", "))
        } else {
            let body: Vec<String> = rows
                .iter()
                .map(|r| r.iter().map(cell).collect::<Vec<_>>().join(" & "))
                .collect();
            body.join(" \\ ")
        };
        Ok(Some(Atom::new(text)))
    }
}

fn negated(a: &str) -> String {
    match a.trim() {
        "=" => "!=".into(),
        "<" => "lt.not".into(),
        ">" => "gt.not".into(),
        "<=" => "lt.eq.not".into(),
        ">=" => "gt.eq.not".into(),
        "tilde.op" => "tilde.not".into(),
        t @ ("in" | "equiv" | "approx" | "subset" | "subset.eq" | "supset" | "supset.eq"
        | "parallel" | "exists" | "tilde.eq" | "tilde.equiv") => {
            format!("{t}.not")
        }
        t => format!("cancel({t})"),
    }
}

const COLOR: char = '\0';

fn colored(color: &str, body: &str) -> String {
    format!("#text(fill: {color}, ${body}$)")
}

fn join(toks: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut run: Vec<&str> = Vec::new();
    let mut color = "";
    let mut flush = |run: &mut Vec<&str>, color: &str| {
        if !run.is_empty() {
            let body = std::mem::take(run).join(" ");
            out.push(if color.is_empty() {
                body
            } else {
                colored(color, &body)
            });
        }
    };
    for t in toks {
        if let Some(next) = t.strip_prefix(COLOR) {
            flush(&mut run, color);
            color = next;
        } else if !color.is_empty() && matches!(t.as_str(), "&" | "\\") {
            flush(&mut run, color);
            run.push(t);
            flush(&mut run, "");
        } else {
            run.push(t);
        }
    }
    flush(&mut run, color);
    out.join(" ")
}

fn typst_color(model: &str, value: &str) -> Option<String> {
    let rgb = |v: [f64; 3]| {
        let [r, g, b] = v.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        format!("rgb({r}, {g}, {b})")
    };
    let parts = |scale: f64| -> Option<[f64; 3]> {
        let v: Vec<f64> = value
            .split(',')
            .map(|p| p.trim().parse::<f64>().map(|c| c / scale))
            .collect::<Result<_, _>>()
            .ok()?;
        v.try_into().ok()
    };
    let hex = |h: &str| {
        let n = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6)?;
        let [_, r, g, b] = n.to_be_bytes();
        Some(format!("rgb({r}, {g}, {b})"))
    };
    match model {
        "HTML" => return hex(value),
        "RGB" => return parts(255.0).map(rgb),
        "rgb" => return parts(1.0).map(rgb),
        "gray" => return value.parse().ok().map(|g| rgb([g; 3])),
        _ => {}
    }
    if let Some(h) = value.strip_prefix('#') {
        return hex(h);
    }
    Some(rgb(match value {
        "red" => [1.0, 0.0, 0.0],
        "green" => [0.0, 1.0, 0.0],
        "blue" => [0.0, 0.0, 1.0],
        "cyan" => [0.0, 1.0, 1.0],
        "magenta" => [1.0, 0.0, 1.0],
        "yellow" => [1.0, 1.0, 0.0],
        "white" => [1.0; 3],
        "gray" => [0.5; 3],
        "darkgray" => [0.25; 3],
        "lightgray" => [0.75; 3],
        "brown" => [0.75, 0.5, 0.25],
        "lime" => [0.75, 1.0, 0.0],
        "olive" => [0.5, 0.5, 0.0],
        "orange" => [1.0, 0.5, 0.0],
        "pink" => [1.0, 0.75, 0.75],
        "purple" => [0.75, 0.0, 0.25],
        "teal" => [0.0, 0.5, 0.5],
        "violet" => [0.5, 0.0, 0.5],
        _ => return None,
    }))
}

fn length(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    let split = t.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(t.len());
    let (num, unit) = t.split_at(split);
    let n: f64 = num
        .trim()
        .parse()
        .map_err(|_| format!("unsupported length `{t}`"))?;
    Ok(match unit.trim() {
        u @ ("pt" | "mm" | "cm" | "in" | "em") => format!("{n}{u}"),
        "ex" => format!("{}em", n / 2.0),
        _ => return Err(format!("unsupported length `{t}`")),
    })
}

fn quote_if_word(s: &str) -> String {
    if !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphabetic()) && s.len() > 1 {
        format!("\"{s}\"")
    } else {
        s.to_string()
    }
}

fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' | '\r' => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn latex_symbol_char(name: &str) -> Option<char> {
    let t = symbol(name).or_else(|| {
        crate_symbols()
            .binary_search_by_key(&name, |e| e.0)
            .ok()
            .map(|i| crate_symbols()[i].1)
    })?;
    let short = match t {
        "!=" => '≠',
        "-->" => '⟶',
        "->" => '→',
        "<-" => '←',
        "<--" => '⟵',
        "<->" => '↔',
        "<<" => '≪',
        "<=" => '≤',
        "<==>" => '⟺',
        "<=>" => '⇔',
        "==>" => '⟹',
        "=>" => '⇒',
        ">=" => '≥',
        ">>" => '≫',
        "|->" => '↦',
        "oo" => '∞',
        _ => {
            static CHARS: OnceLock<FxHashMap<&str, char>> = OnceLock::new();
            let m = CHARS.get_or_init(|| {
                let mut m = FxHashMap::default();
                for s in crate::symbols() {
                    if let Some(c) = s.ch {
                        m.entry(s.name.as_str()).or_insert(c);
                    }
                }
                m
            });
            return m.get(t).copied();
        }
    };
    Some(short)
}

const SYMBOLS: &[(&str, &str)] = &[
    ("alpha", "alpha"),
    ("beta", "beta"),
    ("gamma", "gamma"),
    ("delta", "delta"),
    ("epsilon", "epsilon.alt"),
    ("varepsilon", "epsilon"),
    ("zeta", "zeta"),
    ("eta", "eta"),
    ("theta", "theta"),
    ("vartheta", "theta.alt"),
    ("iota", "iota"),
    ("kappa", "kappa"),
    ("varkappa", "kappa.alt"),
    ("lambda", "lambda"),
    ("mu", "mu"),
    ("nu", "nu"),
    ("xi", "xi"),
    ("pi", "pi"),
    ("varpi", "pi.alt"),
    ("rho", "rho"),
    ("varrho", "rho.alt"),
    ("sigma", "sigma"),
    ("varsigma", "sigma.alt"),
    ("tau", "tau"),
    ("upsilon", "upsilon"),
    ("phi", "phi.alt"),
    ("varphi", "phi"),
    ("chi", "chi"),
    ("psi", "psi"),
    ("omega", "omega"),
    ("Gamma", "Gamma"),
    ("Delta", "Delta"),
    ("Theta", "Theta"),
    ("Lambda", "Lambda"),
    ("Xi", "Xi"),
    ("Pi", "Pi"),
    ("Sigma", "Sigma"),
    ("Upsilon", "Upsilon"),
    ("Phi", "Phi"),
    ("Psi", "Psi"),
    ("Omega", "Omega"),
    ("sum", "sum"),
    ("prod", "product"),
    ("coprod", "product.co"),
    ("int", "integral"),
    ("iint", "integral.double"),
    ("iiint", "integral.triple"),
    ("oint", "integral.cont"),
    ("bigcup", "union.big"),
    ("bigcap", "inter.big"),
    ("bigoplus", "plus.o.big"),
    ("bigotimes", "times.o.big"),
    ("bigvee", "or.big"),
    ("bigwedge", "and.big"),
    ("sin", "sin"),
    ("cos", "cos"),
    ("tan", "tan"),
    ("cot", "cot"),
    ("sec", "sec"),
    ("csc", "csc"),
    ("arcsin", "arcsin"),
    ("arccos", "arccos"),
    ("arctan", "arctan"),
    ("sinh", "sinh"),
    ("cosh", "cosh"),
    ("tanh", "tanh"),
    ("coth", "coth"),
    ("log", "log"),
    ("ln", "ln"),
    ("lg", "lg"),
    ("exp", "exp"),
    ("min", "min"),
    ("max", "max"),
    ("sup", "sup"),
    ("inf", "inf"),
    ("det", "det"),
    ("gcd", "gcd"),
    ("lim", "lim"),
    ("limsup", "limsup"),
    ("liminf", "liminf"),
    ("ker", "ker"),
    ("dim", "dim"),
    ("deg", "deg"),
    ("arg", "arg"),
    ("hom", "hom"),
    ("Pr", "Pr"),
    ("leq", "<="),
    ("le", "<="),
    ("geq", ">="),
    ("ge", ">="),
    ("neq", "!="),
    ("ne", "!="),
    ("ll", "<<"),
    ("gg", ">>"),
    ("approx", "approx"),
    ("equiv", "equiv"),
    ("sim", "tilde.op"),
    ("simeq", "tilde.eq"),
    ("cong", "tilde.equiv"),
    ("propto", "prop"),
    ("doteq", "dot(eq)"),
    ("prec", "prec"),
    ("succ", "succ"),
    ("preceq", "prec.eq"),
    ("succeq", "succ.eq"),
    ("in", "in"),
    ("notin", "in.not"),
    ("ni", "in.rev"),
    ("subset", "subset"),
    ("subseteq", "subset.eq"),
    ("supset", "supset"),
    ("supseteq", "supset.eq"),
    ("nsubseteq", "subset.eq.not"),
    ("perp", "perp"),
    ("parallel", "parallel"),
    ("mid", "bar.v"),
    ("nmid", "divides.not"),
    ("models", "tack.r.double"),
    ("vdash", "tack.r"),
    ("dashv", "tack.l"),
    ("to", "->"),
    ("rightarrow", "->"),
    ("leftarrow", "<-"),
    ("gets", "<-"),
    ("leftrightarrow", "<->"),
    ("Rightarrow", "=>"),
    ("Leftarrow", "arrow.l.double"),
    ("Leftrightarrow", "<=>"),
    ("implies", "==>"),
    ("iff", "<==>"),
    ("mapsto", "|->"),
    ("longrightarrow", "-->"),
    ("longleftarrow", "<--"),
    ("Longrightarrow", "==>"),
    ("Longleftrightarrow", "<==>"),
    ("uparrow", "arrow.t"),
    ("downarrow", "arrow.b"),
    ("hookrightarrow", "arrow.r.hook"),
    ("rightharpoonup", "harpoon.rt"),
    ("leadsto", "arrow.r.squiggly"),
    ("cdot", "dot.op"),
    ("times", "times"),
    ("div", "div"),
    ("pm", "plus.minus"),
    ("mp", "minus.plus"),
    ("ast", "ast"),
    ("star", "star"),
    ("circ", "compose"),
    ("bullet", "bullet"),
    ("oplus", "plus.o"),
    ("otimes", "times.o"),
    ("ominus", "minus.o"),
    ("odot", "dot.o"),
    ("cup", "union"),
    ("cap", "inter"),
    ("setminus", "without"),
    ("wedge", "and"),
    ("land", "and"),
    ("vee", "or"),
    ("lor", "or"),
    ("sqcup", "union.sq"),
    ("sqcap", "inter.sq"),
    ("wr", "wreath"),
    ("dagger", "dagger"),
    ("ddagger", "dagger.double"),
    ("infty", "oo"),
    ("partial", "partial"),
    ("nabla", "nabla"),
    ("emptyset", "emptyset"),
    ("varnothing", "emptyset"),
    ("forall", "forall"),
    ("exists", "exists"),
    ("nexists", "exists.not"),
    ("neg", "not"),
    ("lnot", "not"),
    ("ldots", "dots.h"),
    ("dots", "dots.h"),
    ("dotsc", "dots.h"),
    ("dotsb", "dots.h"),
    ("dotsm", "dots.h"),
    ("dotsi", "dots.h"),
    ("hdots", "dots.h"),
    ("cdots", "dots.h.c"),
    ("vdots", "dots.v"),
    ("ddots", "dots.down"),
    ("angle", "angle"),
    ("triangle", "triangle.stroked.t"),
    ("square", "square.stroked"),
    ("Box", "square.stroked"),
    ("prime", "prime"),
    ("hbar", "planck"),
    ("hslash", "planck"),
    ("ell", "ell"),
    ("Re", "Re"),
    ("Im", "Im"),
    ("aleph", "aleph"),
    ("wp", "pee"),
    ("top", "top"),
    ("bot", "bot"),
    ("therefore", "therefore"),
    ("because", "because"),
    ("degree", "degree"),
    ("checkmark", "checkmark"),
    ("langle", "chevron.l"),
    ("rangle", "chevron.r"),
    ("lfloor", "floor.l"),
    ("rfloor", "floor.r"),
    ("lceil", "ceil.l"),
    ("rceil", "ceil.r"),
    ("lbrace", "brace.l"),
    ("rbrace", "brace.r"),
    ("lbrack", "bracket.l"),
    ("rbrack", "bracket.r"),
    ("vert", "bar.v"),
    ("Vert", "bar.v.double"),
    ("backslash", "backslash"),
    ("lvert", "bar.v"),
    ("rvert", "bar.v"),
    ("lVert", "bar.v.double"),
    ("rVert", "bar.v.double"),
    ("beth", "beth"),
    ("gimel", "gimel"),
    ("daleth", "daleth"),
    ("digamma", "digamma"),
    ("coloneqq", "colon.eq"),
    ("impliedby", "arrow.l.double.long"),
    ("blacksquare", "square.filled"),
    ("enspace", "space.en"),
    ("asymp", "≍"),
    ("eth", "ð"),
    ("surd", "sqrt(\"\")"),
];

pub(crate) fn latex_names() -> impl Iterator<Item = &'static str> {
    SYMBOLS
        .iter()
        .chain(crate_symbols())
        .map(|e| e.0)
        .filter(|n| n.bytes().all(|b| b.is_ascii_alphabetic()))
}

fn symbol(name: &str) -> Option<&'static str> {
    static MAP: OnceLock<FxHashMap<&str, &str>> = OnceLock::new();
    MAP.get_or_init(|| SYMBOLS.iter().rev().copied().collect())
        .get(name)
        .copied()
}

fn crate_symbol(name: &str) -> Option<&'static str> {
    static NAMES: OnceLock<rustc_hash::FxHashSet<&str>> = OnceLock::new();
    let t = *tex2typst_rs::map::SYMBOL_MAP.get(name)?;
    let names = NAMES.get_or_init(|| {
        crate::symbols()
            .iter()
            .filter(|s| !s.deprecated)
            .map(|s| s.name.as_str())
            .collect()
    });
    (names.contains(t) || (!t.is_empty() && !t.is_ascii())).then_some(t)
}

fn crate_symbols() -> &'static [(&'static str, &'static str)] {
    static LIST: OnceLock<Vec<(&str, &str)>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut v: Vec<(&str, &str)> = tex2typst_rs::map::SYMBOL_MAP
            .entries()
            .filter(|(n, _)| symbol(n).is_none())
            .filter_map(|(n, _)| Some((*n, crate_symbol(n)?)))
            .filter(|(n, t)| latex_to_typst(&format!("\\{n}")).is_ok_and(|o| o == *t))
            .collect();
        v.sort_unstable();
        v
    })
}

pub fn latex_command(ch: char) -> Option<&'static str> {
    static MAP: OnceLock<FxHashMap<char, &str>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = FxHashMap::default();
        for &(n, _) in SYMBOLS.iter().chain(crate_symbols()) {
            if n.bytes().all(|b| b.is_ascii_alphabetic())
                && let Some(c) = latex_symbol_char(n)
            {
                m.entry(c).or_insert(n);
            }
        }
        m
    })
    .get(&ch)
    .copied()
}

pub fn latex_for(ch: char) -> Option<String> {
    let Some((font, base)) = math_alphabet(ch) else {
        return latex_command(ch).map(|c| format!("\\{c}"));
    };
    let base = match base {
        'A'..='Z' | 'a'..='z' | '0'..='9' => base.to_string(),
        c => format!("\\{}", latex_command(c)?),
    };
    Some(match font {
        "" => base,
        f => format!("\\{f}{{{base}}}"),
    })
}

fn math_alphabet(ch: char) -> Option<(&'static str, char)> {
    let letterlike = match ch {
        'ℂ' | 'ℍ' | 'ℕ' | 'ℙ' | 'ℚ' | 'ℝ' | 'ℤ' => Some("mathbb"),
        'ℬ' | 'ℰ' | 'ℱ' | 'ℋ' | 'ℐ' | 'ℒ' | 'ℳ' | 'ℛ' => Some("mathcal"),
        'ℭ' | 'ℌ' | 'ℑ' | 'ℜ' | 'ℨ' => Some("mathfrak"),
        'ℎ' => Some(""),
        _ => None,
    };
    let base = |c: char| c.nfkc().next().filter(|b| *b != c && b.is_alphanumeric());
    if let Some(f) = letterlike {
        return Some((f, base(ch)?));
    }
    let n = u32::from(ch);
    let font = match n {
        0x1D400..=0x1D6A3 => match (n - 0x1D400) / 52 {
            0 => "mathbf",
            1 => "",
            2 => "boldsymbol",
            3 => "mathcal",
            5 => "mathfrak",
            6 => "mathbb",
            8 => "mathsf",
            12 => "mathtt",
            _ => return None,
        },
        0x1D6A8..=0x1D7C9 => match (n - 0x1D6A8) / 58 {
            0 => "boldsymbol",
            1 => "",
            _ => return None,
        },
        0x1D7CE..=0x1D7FF => match (n - 0x1D7CE) / 10 {
            0 => "mathbf",
            1 => "mathbb",
            2 => "mathsf",
            4 => "mathtt",
            _ => return None,
        },
        _ => return None,
    };
    Some((font, base(ch)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> String {
        latex_to_typst(s).unwrap_or_else(|e| format!("ERR {e}"))
    }

    #[test]
    fn letters_digits_and_operators() {
        assert_eq!(c("ab+12"), "a b + 12");
        assert_eq!(c("x=1.5"), "x = 1.5");
        assert_eq!(c("a/b"), "a \\/ b");
        assert_eq!(c("a,b;c"), "a comma b semi c");
        assert_eq!(c("(a)[b]"), "paren.l a paren.r bracket.l b bracket.r");
    }

    #[test]
    fn scripts() {
        assert_eq!(c("x^2"), "x^(2)");
        assert_eq!(c("x_{i,j}^{n+1}"), "x_(i comma j)^(n + 1)");
        assert_eq!(c("e^{-x}"), "e^(minus x)");
        assert_eq!(c("f'(x)"), "f' paren.l x paren.r");
        assert_eq!(c("\\sum_{i=1}^n a_i"), "sum_(i = 1)^(n) a_(i)");
    }

    #[test]
    fn fractions_and_roots() {
        assert_eq!(c("\\frac{a}{b}"), "frac(a, b)");
        assert_eq!(c("\\frac12"), "frac(1, 2)");
        assert_eq!(c("\\sqrt{x^2+y^2}"), "sqrt(x^(2) + y^(2))");
        assert_eq!(c("\\sqrt[3]{x}"), "root(3, x)");
        assert_eq!(c("\\binom{n}{k}"), "binom(n, k)");
    }

    #[test]
    fn fonts_and_text() {
        assert_eq!(c("\\mathbb{R}"), "bb(R)");
        assert_eq!(c("\\mathbf{v}"), "bold(v)");
        assert_eq!(c("\\mathrm{d}x"), "upright(d) x");
        assert_eq!(c("\\mathrm{sin}"), "upright(\"sin\")");
        assert_eq!(c("\\text{if } x"), "\"if \" x");
        assert_eq!(c("\\operatorname{rank} A"), "op(\"rank\") A");
        assert_eq!(c("\\text{a \"q\"}"), "\"a \\\"q\\\"\"");
    }

    #[test]
    fn symbols() {
        assert_eq!(c("\\alpha\\leq\\beta"), "alpha <= beta");
        assert_eq!(
            ["alpha", "leq", "cdot", "infty", "frac"].map(super::latex_symbol_char),
            [Some('α'), Some('≤'), Some('⋅'), Some('∞'), None]
        );
        assert_eq!(
            ['α', '≤', '⋅', '∞', '→', 'x'].map(super::latex_command),
            [
                Some("alpha"),
                Some("leq"),
                Some("cdot"),
                Some("infty"),
                Some("to"),
                None
            ]
        );
        assert_eq!(c("a\\cdot b\\times c"), "a dot.op b times c");
        assert_eq!(
            c("\\int_0^\\infty e^{-x}\\,dx"),
            "integral_(0)^(oo) e^(minus x) thin d x"
        );
        assert_eq!(c("A\\to B"), "A -> B");
    }

    #[test]
    fn left_right() {
        assert_eq!(c("\\left( a \\right)"), "lr(paren.l a paren.r)");
        assert_eq!(c("\\left\\{ a, b \\right."), "lr(brace.l a comma b)");
        assert_eq!(c("\\left[0,1\\right)"), "lr(bracket.l 0 comma 1 paren.r)");
        assert_eq!(
            c("\\left\\langle x \\right\\rangle"),
            "lr(chevron.l x chevron.r)"
        );
        assert!(c("\\left( a").starts_with("ERR"));
        assert!(c("a \\right)").starts_with("ERR"));
    }

    #[test]
    fn environments() {
        assert_eq!(
            c("\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}"),
            "mat(delim: \"(\", a, b; c, d)"
        );
        assert_eq!(
            c("\\begin{matrix}1&2\\\\3&4\\\\\\end{matrix}"),
            "mat(delim: #none, 1, 2; 3, 4)"
        );
        assert_eq!(
            c("\\begin{cases} x & x>0 \\\\ 0 & \\text{else} \\end{cases}"),
            "cases(x quad x > 0, 0 quad \"else\")"
        );
        assert_eq!(
            c("\\begin{aligned} a &= b \\\\ c &= d \\end{aligned}"),
            "a & = b \\ c & = d"
        );
        assert!(c("\\begin{pmatrix} a").starts_with("ERR"));
        assert!(c("\\begin{foo} a \\end{foo}").starts_with("ERR"));
        assert!(c("\\begin{pmatrix} a \\end{bmatrix}").starts_with("ERR"));
    }

    #[test]
    fn a_row_gap_after_the_last_row_adds_nothing() {
        assert_eq!(
            c(r"\begin{matrix} a \\ b \\[10pt] \end{matrix}"),
            c(r"\begin{matrix} a \\ b \end{matrix}")
        );
        assert!(c(r"\begin{matrix} a \\[2pt] b \\[9pt] \end{matrix}").contains("2pt"));
    }

    #[test]
    fn one_sided_phantoms() {
        assert_eq!(c("\\phantom{x}"), "#hide($x$)");
        assert_eq!(c("\\mathstrut"), "#hide($paren.l$)");
        assert_eq!(
            c("\\hphantom{x^2}"),
            "class(\"unary\", #context box(width: measure($x^(2)$).width))"
        );
        assert_eq!(
            c("\\vphantom{x^2}"),
            "class(\"unary\", #box(width: 0pt, hide($x^(2)$)))"
        );
    }

    #[test]
    fn extended_forms() {
        assert_eq!(
            c("\\pmatrix{a & b \\cr c & d}"),
            "mat(delim: \"(\", a, b; c, d)"
        );
        assert_eq!(
            c("\\bmatrix{1 & 0 \\cr 0 & 1}"),
            "mat(delim: \"[\", 1, 0; 0, 1)"
        );
        assert_eq!(c("\\matrix{a \\cr b}"), "mat(delim: #none, a; b)");
        assert_eq!(
            c("\\cases{1 & x>0 \\cr 0 & x<0}"),
            "cases(1 quad x > 0, 0 quad x < 0)"
        );
        assert_eq!(
            c("\\pmatrix{a \\cr [b]}"),
            "mat(delim: \"(\", a; bracket.l b bracket.r)"
        );
        assert_eq!(
            c("\\begin{matrix} a \\\\[2pt] b \\end{matrix}"),
            "mat(delim: #none, row-gap: #(0.2em + 2pt), a; b)"
        );
        assert_eq!(
            c("\\begin{pmatrix} a \\\\[1ex] b \\\\[3pt] c \\end{pmatrix}"),
            "mat(delim: \"(\", row-gap: #(0.2em + 0.5em), a; b; c)"
        );
        assert_eq!(
            c("\\begin{cases} a \\\\[-1pt] b \\end{cases}"),
            "cases(gap: #(0.2em + -1pt), a, b)"
        );
        assert_eq!(
            c("\\begin{rcases} a \\\\[2pt] b \\end{rcases}"),
            "cases(reverse: #true, gap: #(0.2em + 2pt), a, b)"
        );
        assert_eq!(
            c("\\begin{matrix} a \\\\[\\baselineskip] b \\end{matrix}"),
            "mat(delim: #none, a; b)"
        );
        assert!(c("\\pmatrix{a & b").starts_with("ERR"));
        assert!(c("\\pmatrix a").starts_with("ERR"));
        assert_eq!(
            c("\\begin{Bmatrix} a \\end{Bmatrix}"),
            "mat(delim: \"{\", a)"
        );
        assert_eq!(
            c("\\begin{vmatrix} a \\end{vmatrix}"),
            "mat(delim: \"|\", a)"
        );
        assert_eq!(
            c("\\begin{Vmatrix} a \\end{Vmatrix}"),
            "mat(delim: \"‖\", a)"
        );
        assert_eq!(
            c("\\begin{smallmatrix} a & b \\end{smallmatrix}"),
            "mat(delim: #none, a, b)"
        );
        assert_eq!(
            c("\\begin{array}{cc} 1 & 2 \\cr 3 & 4 \\end{array}"),
            "mat(delim: #none, 1, 2; 3, 4)"
        );
        assert_eq!(
            c("\\begin{align*} a &= b \\\\ c &= d \\end{align*}"),
            "a & = b \\ c & = d"
        );
        assert_eq!(c("\\begin{gather} a \\\\ b \\end{gather}"), "a \\ b");
        assert_eq!(
            c("\\begin{equation} E = m c^2 \\end{equation}"),
            "E = m c^(2)"
        );
        assert_eq!(c("\\dfrac{a}{b}"), "display(frac(a, b))");
        assert_eq!(c("\\tfrac12"), "inline(frac(1, 2))");
        assert_eq!(c("\\cfrac{1}{1+x}"), "display(frac(1, 1 + x))");
        assert_eq!(c("\\dbinom{n}{k}"), "display(binom(n, k))");
        assert_eq!(c("a \\not= b"), "a != b");
        assert_eq!(c("x \\not\\in A"), "x in.not A");
        assert_eq!(c("\\not\\le"), "lt.eq.not");
        assert_eq!(c("\\not\\subseteq"), "subset.eq.not");
        assert_eq!(c("\\not\\mid"), "cancel(bar.v)");
        assert_eq!(
            c("\\xrightarrow{f}"),
            "stretch(->, size: #(100% + 0.8em))^(f)"
        );
        assert_eq!(
            c("\\xleftarrow[g]{}"),
            "stretch(<-, size: #(100% + 0.8em))_(g)"
        );
        assert_eq!(
            c("a\\hspace{1em}b\\hspace*{-2.5pt}c\\hspace{2ex}"),
            "a #h(1em) b #h(-2.5pt) c #h(1em)"
        );
        assert!(c("\\hspace{\\fill}").starts_with("ERR"));
        assert_eq!(
            c("\\sum_{\\substack{i<n \\\\ j<m}}"),
            "sum_(i < n \\ j < m)"
        );
        assert_eq!(
            c("\\mathit{x}\\mathsf{A}\\mathtt{t}\\boldsymbol{\\mu}"),
            "italic(x) sans(A) mono(t) bold(mu)"
        );
        assert_eq!(
            c("\\left. \\frac{a}{b} \\right|_0"),
            "lr(frac(a, b) bar.v)_(0)"
        );
        assert_eq!(c("\\boxed{x}"), "#box(stroke: 0.5pt, inset: 3pt, $ x $)");
        assert_eq!(c("a \\quad b \\qquad c \\, d"), "a quad b wide c thin d");
    }

    #[test]
    fn braces_and_limits() {
        assert_eq!(c("\\underbrace{a+b}_{n}"), "underbrace(a + b, n)");
        assert_eq!(c("\\overbrace{a+b}^{n}"), "overbrace(a + b, n)");
        assert_eq!(c("\\sum\\limits_{i}"), "limits(sum)_(i)");
        assert_eq!(c("{a+b}^2"), "a + b^(2)");
    }

    #[test]
    fn errors() {
        assert_eq!(c("\\foo"), "ERR unsupported LaTeX command `\\foo`");
        assert!(c("a}").starts_with("ERR"));
        assert!(c("{a").starts_with("ERR"));
        assert!(c("x^").starts_with("ERR"));
        assert!(c("x^2^3").starts_with("ERR"));
        assert_eq!(c(""), "");
        assert_eq!(c("   "), "");
    }

    #[test]
    fn never_panics_on_junk() {
        let mut seed = 12345u64;
        let alphabet: Vec<&str> = vec![
            "\\",
            "{",
            "}",
            "^",
            "_",
            "&",
            "\\\\",
            "\\left",
            "\\right",
            "\\begin{pmatrix}",
            "\\end{pmatrix}",
            "\\frac",
            "a",
            "1",
            " ",
            "é",
            "[",
            "]",
            "\\sqrt",
            "\\text{",
            "'",
            "$",
            "\\underbrace",
        ];
        for _ in 0..3000 {
            let mut s = String::new();
            for _ in 0..12 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                s.push_str(alphabet[(seed >> 33) as usize % alphabet.len()]);
            }
            let _ = latex_to_typst(&s);
        }
        let deep = "{".repeat(5000);
        assert!(latex_to_typst(&deep).is_err());
        let deep = "\\frac".repeat(5000);
        let _ = latex_to_typst(&deep);
    }

    #[test]
    fn colours_reach_typst_with_the_scope_latex_gives_them() {
        let red = |b: &str| format!("#text(fill: rgb(255, 0, 0), ${b}$)");
        assert_eq!(
            c(r"a + \textcolor{red}{x}^2"),
            format!("a + {}^(2)", red("x"))
        );
        assert_eq!(c(r"a \color{red} x + y"), format!("a {}", red("x + y")));
        assert_eq!(c(r"{\color{red} x} y"), format!("{} y", red("x")));
        assert_eq!(
            c(r"\color{red} x \color{black} y"),
            format!("{} #text(fill: black, $y$)", red("x"))
        );
        assert_eq!(
            c(r"\textcolor{red}{x \textcolor{black}{y}}"),
            red("x #text(fill: black, $y$)")
        );
        assert_eq!(c(r"\textcolor{black}{x} + \color{black} y"), "x + y");
        assert_eq!(
            c(r"\color{red} x \color{blue} y"),
            format!("{} #text(fill: rgb(0, 0, 255), $y$)", red("x"))
        );
        assert_eq!(
            c(r"\begin{pmatrix} \color{red} a & b \\ c & d \end{pmatrix}"),
            format!("mat(delim: \"(\", {}, b; c, d)", red("a"))
        );
        assert_eq!(
            c(r"\color{red} a &= b \\ c"),
            format!("{} & {} \\ {}", red("a"), red("= b"), red("c"))
        );
        for same in [
            r"\textcolor{#ff0000}{x}",
            r"\textcolor[HTML]{FF0000}{x}",
            r"\textcolor[RGB]{255, 0, 0}{x}",
            r"\textcolor[rgb]{1,0,0}{x}",
        ] {
            assert_eq!(c(same), red("x"), "{same}");
        }
        assert_eq!(c(r"\textcolor{mycolour}{x} + \color{mycolour} y"), "x + y");
        assert_eq!(c(r"\color{red}"), "");
    }
}
