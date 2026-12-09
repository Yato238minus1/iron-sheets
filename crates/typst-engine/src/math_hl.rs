use std::ops::Range;

use typst_syntax::{LinkedNode, parse_math};

use crate::TypTok;
use crate::highlight::{fill_gaps, push, walk};

pub fn math_tokens(src: &str, latex: bool, out: &mut Vec<(Range<usize>, TypTok)>) {
    out.clear();
    if src.is_empty() {
        return;
    }
    if latex {
        latex_tokens(src, out);
    } else {
        let root = parse_math(src);
        walk(&LinkedNode::new(&root), TypTok::Text, out);
        out.iter_mut()
            .filter(|(_, t)| *t == TypTok::Error)
            .for_each(|(_, t)| *t = TypTok::Text);
    }
    fill_gaps(src.len(), out);
}

fn latex_tokens(src: &str, out: &mut Vec<(Range<usize>, TypTok)>) {
    let b = src.as_bytes();
    let mut i = 0;
    let mut env_name = false;
    while i < b.len() {
        let start = i;
        let tok = match b[i] {
            b'\\' if b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) => {
                i += 1;
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let name = &src[start + 1..i];
                env_name = matches!(name, "begin" | "end");
                if env_name {
                    push(out, start..i, TypTok::Keyword);
                    continue;
                }
                TypTok::Function
            }
            b'\\' if b.get(i + 1) == Some(&b'\\') => {
                i += 2;
                TypTok::MathOp
            }
            b'\\' => {
                i += 1;
                if let Some(c) = src[i..].chars().next() {
                    i += c.len_utf8();
                }
                TypTok::Escape
            }
            b'%' => {
                i = memchr_nl(b, i);
                TypTok::Comment
            }
            b'{' if env_name => {
                push(out, i..i + 1, TypTok::MathDelim);
                i += 1;
                let s = i;
                while i < b.len() && b[i] != b'}' && b[i] != b'\n' {
                    i += 1;
                }
                push(out, s..i, TypTok::String);
                env_name = false;
                continue;
            }
            b'{' | b'}' | b'[' | b']' => {
                i += 1;
                TypTok::MathDelim
            }
            b'^' | b'_' | b'&' | b'\'' => {
                i += 1;
                TypTok::MathOp
            }
            c if c.is_ascii_digit() => {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
                TypTok::Number
            }
            b'+' | b'-' | b'*' | b'/' | b'=' | b'<' | b'>' | b'(' | b')' | b'|' | b',' | b'!' => {
                i += 1;
                TypTok::Punct
            }
            _ => {
                i += src[i..].chars().next().map_or(1, char::len_utf8);
                TypTok::Text
            }
        };
        if !matches!(b[start], b' ' | b'\t' | b'\n' | b'\r') {
            env_name &= b[start] == b'\\';
        }
        push(out, start..i, tok);
    }
}

fn memchr_nl(b: &[u8], from: usize) -> usize {
    b[from..]
        .iter()
        .position(|&c| c == b'\n')
        .map_or(b.len(), |p| from + p)
}
