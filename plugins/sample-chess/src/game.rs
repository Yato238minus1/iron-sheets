use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::zobrist::Zobrist64;
use shakmaty::{CastlingMode, Chess, Color, EnPassantMode, Move, Position, Role, Square};
use std::ops::Range;

pub const FENCE: &str = "```chess";
const WRAP: usize = 80;

pub struct Game {
    pub sans: Vec<String>,
    pub pos: Chess,
    pub last: Option<Move>,
    pub error: Option<String>,
    pub result: Option<String>,
    start_black: bool,
    source: Source,
    hashes: Vec<Zobrist64>,
}

struct Source {
    text: String,
    result_tag: Option<Range<usize>>,
    movetext: usize,
    result: Option<Range<usize>>,
    end: usize,
    last_move: usize,
    number: usize,
    line_comment: Range<usize>,
    plies: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    Mate(Color),
    Stalemate,
    Material,
    Repetition,
    FiftyMoves,
    Result(String),
}

pub fn block(text: &str) -> Option<Range<usize>> {
    let mut at = 0;
    let mut body = None;
    for line in text.split_inclusive('\n') {
        let end = at + line.len();
        let t = line.trim_end();
        match body {
            None if t == FENCE => body = Some(end),
            Some(start) if t.starts_with("```") => return Some(start..at),
            _ => {}
        }
        at = end;
    }
    body.map(|start| start..text.len())
}

pub fn new_block() -> String {
    let g = Game::parse(
        "[Event \"Casual game\"]\n[White \"White\"]\n[Black \"Black\"]\n[Result \"*\"]\n",
    );
    format!("{FENCE}\n{}```\n", g.write())
}

struct Tokens {
    words: Vec<Range<usize>>,
    end: usize,
    line_comment: Range<usize>,
}

fn tokens(b: &[u8]) -> Tokens {
    let mut words = Vec::new();
    let (mut open, mut depth) = (0, 0usize);
    let mut line_comment = 0..0;
    let mut i = 0;
    while i < b.len() {
        let find = |c: u8| b[i..].iter().position(|&x| x == c).map(|n| i + n);
        match b[i] {
            b'{' => match find(b'}') {
                Some(close) => i = close,
                None => {
                    let end = if depth > 0 { open } else { i };
                    return Tokens {
                        words,
                        end,
                        line_comment,
                    };
                }
            },
            b';' => {
                let end = find(b'\n').unwrap_or(b.len());
                if depth == 0 {
                    line_comment = i..end;
                }
                i = end;
            }
            b'(' => {
                if depth == 0 {
                    open = i;
                }
                depth += 1;
            }
            b')' => depth = depth.saturating_sub(1),
            c if depth > 0 || c.is_ascii_whitespace() => {}
            _ => {
                let len = b[i..]
                    .iter()
                    .position(|c| c.is_ascii_whitespace() || b"{();".contains(c))
                    .unwrap_or(b.len() - i);
                words.push(i..i + len);
                i += len;
                continue;
            }
        }
        i += 1;
    }
    Tokens {
        words,
        end: if depth > 0 { open } else { b.len() },
        line_comment,
    }
}

fn is_result(s: &str) -> bool {
    matches!(s, "1-0" | "0-1" | "1/2-1/2" | "*")
}

fn header(line: &str) -> Option<(String, String)> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    let (key, rest) = inner.split_once(' ')?;
    let value = rest.trim().strip_prefix('"')?.strip_suffix('"')?;
    Some((
        key.to_string(),
        value.replace("\\\"", "\"").replace("\\\\", "\\"),
    ))
}

impl Game {
    pub fn parse(pgn: &str) -> Game {
        let mut headers: Vec<(String, String)> = Vec::new();
        let (mut result_tag, mut movetext) = (None, 0);
        for line in pgn.split_inclusive('\n') {
            let t = line.trim();
            match header(t) {
                Some(h) => {
                    if h.0 == "Result" && result_tag.is_none() {
                        let open = movetext + line.find('"').unwrap_or(0) + 1;
                        result_tag = Some(open..movetext + line.rfind('"').unwrap_or(0));
                    }
                    headers.push(h);
                }
                None if t.is_empty() => {}
                None => break,
            }
            movetext += line.len();
        }
        let get = |k: &str| headers.iter().find(|h| h.0 == k).map(|h| h.1.clone());
        let mut error = None;
        let start = match get("FEN") {
            None => Chess::default(),
            Some(fen) => match Fen::from_ascii(fen.as_bytes())
                .map_err(|e| e.to_string())
                .and_then(|f| {
                    f.into_position(CastlingMode::Standard)
                        .map_err(|e| e.to_string())
                }) {
                Ok(p) => p,
                Err(e) => {
                    error = Some(format!("bad FEN: {e}"));
                    Chess::default()
                }
            },
        };
        let mut g = Game {
            result: get("Result").filter(|r| r != "*" && is_result(r)),
            sans: Vec::new(),
            start_black: start.turn() == Color::Black,
            source: Source {
                text: pgn.to_string(),
                result_tag,
                movetext,
                result: None,
                end: pgn.len(),
                last_move: 0,
                number: 0,
                line_comment: 0..0,
                plies: 0,
            },
            hashes: vec![start.zobrist_hash(EnPassantMode::Legal)],
            pos: start,
            last: None,
            error,
        };
        if g.error.is_some() {
            return g;
        }
        let found = tokens(&pgn.as_bytes()[movetext..]);
        let shift = |r: Range<usize>| movetext + r.start..movetext + r.end;
        g.source.end = movetext + found.end;
        g.source.line_comment = shift(found.line_comment);
        for at in found.words.into_iter().map(shift) {
            let tok = &pgn[at.clone()];
            if is_result(tok) {
                if tok != "*" {
                    g.result = Some(tok.to_string());
                }
                g.source.result = Some(at);
                break;
            }
            let san = tok
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start_matches('.');
            if san.is_empty() || san.starts_with('$') {
                if san.is_empty() {
                    g.source.number = at.end;
                }
                continue;
            }
            let m = SanPlus::from_ascii(san.as_bytes())
                .ok()
                .and_then(|s| s.san.to_move(&g.pos).ok());
            match m {
                Some(m) => g.play(m),
                None => {
                    g.error = Some(format!("{} {san} is not a legal move", g.move_label()));
                    break;
                }
            }
            g.source.last_move = at.end;
        }
        g.source.plies = g.sans.len();
        g
    }

    fn move_label(&self) -> String {
        let n = self.pos.fullmoves();
        match self.pos.turn() {
            Color::White => format!("{n}."),
            Color::Black => format!("{n}..."),
        }
    }

    pub fn play(&mut self, m: Move) {
        let san = SanPlus::from_move_and_play_unchecked(&mut self.pos, m);
        self.sans.push(san.to_string());
        self.hashes
            .push(self.pos.zobrist_hash(EnPassantMode::Legal));
        self.last = Some(m);
        if self.result.is_none() {
            self.result = match self.end() {
                Some(End::Mate(Color::White)) => Some("1-0".into()),
                Some(End::Mate(Color::Black)) => Some("0-1".into()),
                Some(_) => Some("1/2-1/2".into()),
                None => None,
            };
        }
    }

    pub fn end(&self) -> Option<End> {
        let p = &self.pos;
        let now = self.hashes.last().copied();
        Some(if p.is_checkmate() {
            End::Mate(p.turn().other())
        } else if p.is_stalemate() {
            End::Stalemate
        } else if p.is_insufficient_material() {
            End::Material
        } else if self.hashes.iter().filter(|h| Some(**h) == now).count() >= 3 {
            End::Repetition
        } else if p.halfmoves() >= 100 {
            End::FiftyMoves
        } else {
            End::Result(self.result.clone()?)
        })
    }

    pub fn resign(&mut self) {
        self.result = Some(match self.pos.turn() {
            Color::White => "0-1".into(),
            Color::Black => "1-0".into(),
        });
    }

    pub fn moves(&self, from: Square, to: Square) -> Vec<Move> {
        self.pos
            .legal_moves()
            .into_iter()
            .filter(|m| m.from() == Some(from) && target(m) == to)
            .collect()
    }

    pub fn targets(&self, from: Square) -> Vec<(Square, bool)> {
        let mut out: Vec<(Square, bool)> = Vec::new();
        for m in self
            .pos
            .legal_moves()
            .into_iter()
            .filter(|m| m.from() == Some(from))
        {
            if !out.iter().any(|t| t.0 == target(&m)) {
                out.push((target(&m), m.is_capture()));
            }
        }
        out
    }

    pub fn write(&self) -> String {
        let src = &self.source;
        let result = self.result.as_deref().unwrap_or("*");
        let (at, tail) = match &src.result {
            Some(r) => (r.start, r.end),
            None => {
                let end = src.text[..src.end].trim_end().len();
                (end, end)
            }
        };
        let mut out = src.text[..at].to_string();
        let mut gap = match &src.result {
            Some(_) => "",
            None if at == 0 => "",
            None if at <= src.movetext => "\n\n",
            None if (src.line_comment.start + 1..=src.line_comment.end).contains(&at) => "\n",
            None => " ",
        };
        let mut words = Vec::new();
        let mut n = self.start_fullmoves();
        let mut black = self.start_black;
        let numbered = src.number > 0 && src.number == out.trim_end().len();
        let follows_move = src.last_move > 0 && src.last_move == out.trim_end().len();
        for (i, san) in self.sans.iter().enumerate() {
            if i >= src.plies {
                match (black, i == src.plies && !follows_move) {
                    _ if numbered && i == src.plies => words.push(san.clone()),
                    (false, _) => words.push(format!("{n}. {san}")),
                    (true, true) => words.push(format!("{n}... {san}")),
                    (true, false) => words.push(san.clone()),
                }
            }
            if black {
                n += 1;
            }
            black = !black;
        }
        if !words.is_empty() && gap.is_empty() && out.ends_with(' ') {
            out.pop();
            gap = " ";
        }
        words.push(result.to_string());
        for w in words {
            let col = out.len() - out.rfind('\n').map_or(0, |i| i + 1);
            let full = gap == " " && col + 1 + w.len() > WRAP;
            out.push_str(if full { "\n" } else { gap });
            out.push_str(&w);
            gap = " ";
        }
        out.push_str(&src.text[tail..]);
        if src.result.is_none() && !out.ends_with('\n') {
            out.push('\n');
        }
        if let Some(r) = &src.result_tag {
            out.replace_range(r.clone(), result);
        }
        out
    }

    fn start_fullmoves(&self) -> u32 {
        let ply = self.sans.len() as u32 + u32::from(self.start_black);
        self.pos.fullmoves().get().saturating_sub(ply / 2)
    }
}

fn target(m: &Move) -> Square {
    match m {
        Move::Castle { king, rook } => {
            let file = if rook > king {
                shakmaty::File::G
            } else {
                shakmaty::File::C
            };
            Square::from_coords(file, king.rank())
        }
        m => m.to(),
    }
}

pub fn promotion_roles() -> [Role; 4] {
    [Role::Queen, Role::Rook, Role::Bishop, Role::Knight]
}

pub fn diff(old: &str, new: &str) -> (Range<usize>, String) {
    let mut a = old
        .char_indices()
        .zip(new.chars())
        .find(|((_, x), y)| x != y)
        .map_or(old.len().min(new.len()), |((i, _), _)| i);
    while !new.is_char_boundary(a) {
        a -= 1;
    }
    let mut b = 0;
    let (ob, nb) = (old.as_bytes(), new.as_bytes());
    while b < ob.len() - a && b < nb.len() - a && ob[ob.len() - 1 - b] == nb[nb.len() - 1 - b] {
        b += 1;
    }
    while !old.is_char_boundary(old.len() - b) || !new.is_char_boundary(new.len() - b) {
        b -= 1;
    }
    (a..old.len() - b, new[a..new.len() - b].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sq(s: &str) -> Square {
        s.parse().unwrap()
    }

    fn play(g: &mut Game, from: &str, to: &str) {
        let m = g.moves(sq(from), sq(to));
        assert_eq!(m.len(), 1, "{from}{to}: {m:?}");
        g.play(m[0]);
    }

    #[test]
    fn pgn_round_trips_and_replays() {
        let pgn = "[Event \"Casual game\"]\n[White \"Ann\"]\n[Black \"Bo\"]\n[Result \"*\"]\n\n1. e4 e5 2. Nf3 Nc6 *\n";
        let g = Game::parse(pgn);
        assert_eq!(g.error, None);
        assert_eq!(g.sans, ["e4", "e5", "Nf3", "Nc6"]);
        assert_eq!(g.write(), pgn);
        assert_eq!(g.pos.turn(), Color::White);
        let last = g.last.unwrap();
        assert_eq!((last.from(), last.to()), (Some(sq("b8")), sq("c6")));
    }

    #[test]
    fn a_move_number_without_a_move_is_used_not_doubled() {
        for (pgn, from, to, want) in [
            ("1. e4 e5 2. *\n", "g1", "f3", "1. e4 e5 2. Nf3 *\n"),
            ("1. e4 e5 2.\n*\n", "g1", "f3", "1. e4 e5 2.\nNf3 *\n"),
            ("1. e4 e5 2.", "g1", "f3", "1. e4 e5 2. Nf3 *\n"),
            ("1. *", "e2", "e4", "1. e4 *\n"),
            ("1. e4 {ü} 1... *", "e7", "e5", "1. e4 {ü} 1... e5 *\n"),
            (
                "1. e4 e5 2. {ü} *",
                "g1",
                "f3",
                "1. e4 e5 2. {ü} 2. Nf3 *\n",
            ),
        ] {
            let mut g = Game::parse(pgn);
            play(&mut g, from, to);
            let t = g.write();
            assert_eq!(t.trim_end(), want.trim_end(), "{pgn:?}");
            assert_eq!(Game::parse(&t).sans, g.sans);
        }
    }

    #[test]
    fn comments_nags_and_variations_stay_when_a_move_is_added() {
        let g = Game::parse("1.e4 {best by test} e5 (1... c5 2. Nf3) 2.Nf3 $1 ; comment\n Nc6");
        assert_eq!(g.error, None);
        assert_eq!(g.sans, ["e4", "e5", "Nf3", "Nc6"]);
        let mut g = Game::parse(
            "1.e4 {größte 🎉 Wahl} e5 (1... c5 2. Nf3)\n2.Nf3 $1 ; Kommentar ü\n* {Ende}\n",
        );
        play(&mut g, "b8", "c6");
        play(&mut g, "f1", "b5");
        let text = g.write();
        assert_eq!(
            text,
            "1.e4 {größte 🎉 Wahl} e5 (1... c5 2. Nf3)\n2.Nf3 $1 ; Kommentar ü\n2... Nc6 3. Bb5 * {Ende}\n"
        );
        let mut again = Game::parse(&text);
        assert_eq!(again.error, None);
        assert_eq!(again.sans, ["e4", "e5", "Nf3", "Nc6", "Bb5"]);
        assert_eq!(again.write(), text);
        again.resign();
        assert!(again.write().ends_with("3. Bb5 1-0 {Ende}\n"));
        let plain = Game::parse("1.e4   e5\n2.Nf3 Nc6");
        assert_eq!(plain.write(), "1.e4   e5\n2.Nf3 Nc6 *\n");
    }

    #[test]
    fn fen_start_round_trips() {
        let pgn = "[SetUp \"1\"]\n[FEN \"4k3/8/8/8/8/8/4P3/4K3 b - - 0 7\"]\n[Result \"*\"]\n\n7... Kd7 8. e4 *\n";
        let g = Game::parse(pgn);
        assert_eq!(g.error, None);
        assert_eq!(g.write(), pgn);
        assert_eq!(
            Fen::from_position(&g.pos, EnPassantMode::Legal).to_string(),
            "8/3k4/8/8/4P3/8/8/4K3 b - - 0 8"
        );
        assert!(
            Game::parse("[FEN \"nonsense\"]\n")
                .error
                .unwrap()
                .starts_with("bad FEN")
        );
    }

    #[test]
    fn illegal_moves_are_rejected_and_stop_the_replay() {
        let g = Game::parse("1. e4 e5 2. Ke3 Nc6 *");
        assert_eq!(g.sans, ["e4", "e5"]);
        assert_eq!(g.error.as_deref(), Some("2. Ke3 is not a legal move"));
        let g = Game::parse("1. e4 Qxh7");
        assert_eq!(g.error.as_deref(), Some("1... Qxh7 is not a legal move"));
        assert!(Game::parse("1. e9").error.is_some());
        let g = Game::parse("");
        assert!(g.moves(sq("e2"), sq("e5")).is_empty());
        assert!(g.moves(sq("e7"), sq("e5")).is_empty(), "not black's turn");
    }

    #[test]
    fn promotion_offers_four_moves_and_writes_the_piece() {
        let mut g = Game::parse("[FEN \"8/P7/8/8/8/8/8/k6K w - - 0 1\"]\n");
        let m = g.moves(sq("a7"), sq("a8"));
        assert_eq!(m.len(), 4);
        let knight = m
            .iter()
            .find(|m| m.promotion() == Some(Role::Knight))
            .unwrap();
        g.play(*knight);
        assert_eq!(g.sans, ["a8=N"]);
    }

    #[test]
    fn castling_through_check_is_refused_and_castling_lands_on_the_king_square() {
        let g = Game::parse("[FEN \"r3k2r/8/8/8/8/8/5r2/R3K2R w KQkq - 0 1\"]\n");
        assert!(g.moves(sq("e1"), sq("g1")).is_empty(), "f1 is attacked");
        assert_eq!(g.moves(sq("e1"), sq("c1")).len(), 1);
        assert!(g.targets(sq("e1")).iter().any(|t| t.0 == sq("c1")));
        let mut g = Game::parse("[FEN \"r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1\"]\n");
        play(&mut g, "e1", "g1");
        assert_eq!(g.sans, ["O-O"]);
    }

    #[test]
    fn game_ends_by_mate_stalemate_and_draw_rules() {
        let mut g = Game::parse("1. f3 e5 2. g4");
        play(&mut g, "d8", "h4");
        assert_eq!(g.end(), Some(End::Mate(Color::Black)));
        assert!(g.write().ends_with("2. g4 Qh4# 0-1\n"));
        let g = Game::parse("[FEN \"7k/5Q2/6K1/8/8/8/8/8 b - - 0 1\"]\n");
        assert_eq!(g.end(), Some(End::Stalemate));
        let g = Game::parse("[FEN \"7k/8/6K1/8/8/8/8/8 b - - 0 1\"]\n");
        assert_eq!(g.end(), Some(End::Material));
        let g = Game::parse("1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 4. Ng1 Ng8");
        assert_eq!(g.end(), Some(End::Repetition));
        assert_eq!(g.result.as_deref(), Some("1/2-1/2"));
        let g = Game::parse("[FEN \"7k/8/6K1/8/8/8/R7/8 w - - 99 80\"]\n80. Ra3");
        assert_eq!(g.end(), Some(End::FiftyMoves));
        let mut g = Game::parse("1. e4");
        g.resign();
        assert_eq!(g.end(), Some(End::Result("1-0".into())));
        assert!(g.write().ends_with("1. e4 1-0\n"));
    }

    #[test]
    fn the_chess_block_is_found_and_a_move_is_a_small_edit() {
        let note = format!("# Game\n\n{}\nafter\n", new_block());
        let r = block(&note).unwrap();
        let body = &note[r.clone()];
        assert!(body.starts_with("[Event \"Casual game\"]"));
        assert!(body.ends_with("*\n"));
        let mut g = Game::parse(body);
        play(&mut g, "e2", "e4");
        let (range, text) = diff(body, &g.write());
        assert_eq!((text.as_str(), &body[range.clone()]), ("1. e4 ", ""));
        let mut edited = note.clone();
        edited.replace_range(r.start + range.start..r.start + range.end, &text);
        assert_eq!(Game::parse(&edited[block(&edited).unwrap()]).sans, ["e4"]);
        assert_eq!(block("no block"), None);
        assert_eq!(
            block("```chess\n1. e4"),
            Some(9..14),
            "an unclosed block runs to the end"
        );
        assert_eq!(diff("aä", "aö"), (1..3, "ö".to_string()));
        assert_eq!(diff("ab", "ab"), (2..2, String::new()));
    }

    #[test]
    fn long_games_wrap_without_moving_earlier_lines() {
        let mut g = Game::parse("");
        for _ in 0..12 {
            for (a, b) in [("g1", "f3"), ("g8", "f6"), ("f3", "g1"), ("f6", "g8")] {
                play(&mut g, a, b);
            }
        }
        let text = g.write();
        assert!(text.lines().all(|l| l.len() <= WRAP), "{text}");
        let before = Game::parse(&text);
        assert_eq!(before.sans, g.sans);
    }

    #[test]
    fn a_move_changes_nothing_but_the_move_and_the_result() {
        let mut later =
            String::from("1. e4 e5 *\n\n[Event \"Zwei\"]\n[Result \"*\"]\n\n1. d4   *\n");
        let game = Game::parse(&later);
        assert_eq!(game.write(), later);
        let mut g = Game::parse(&later);
        play(&mut g, "g1", "f3");
        later.insert_str(9, "2. Nf3 ");
        assert_eq!(g.write(), later, "a second game stays");
        for (text, at, new) in [
            ("1. e4 e5 *\nPlayed in Berlin", 9, "2. Nf3 "),
            ("1. e4 e5 *\n\n\n  Berlin  \n ü\n\n", 9, "2. Nf3 "),
            ("1.e4   e5\n\n*  {Ende}\n", 11, "2. Nf3 "),
            ("1. e4 e5\n", 8, " 2. Nf3 *"),
            ("1. e4 e5", 8, " 2. Nf3 *\n"),
            ("1. e4 e5 {ü\n🎉} $1\t\n", 17, " 2. Nf3 *"),
            ("1. e4 e5 ; ü (\n\n", 14, "\n2. Nf3 *"),
            ("1. e4 (1. d4 ; no ) end\n d5 {)}) e5 *", 36, "2. Nf3 "),
            ("1. e4 e5 {offen * ", 8, " 2. Nf3 *"),
            ("1. e4 e5 (1... c5 {ü}\n * ", 8, " 2. Nf3 *"),
            ("1. e4 {a} e5 {b}*", 16, "2. Nf3 "),
        ] {
            let at = text.char_indices().nth(at).map_or(text.len(), |c| c.0);
            for head in ["", "[Event \"Ü 🎉\"]\n[Result \"*\"]\n\n"] {
                let src = format!("{head}{text}");
                let mut g = Game::parse(&src);
                assert_eq!((g.sans.len(), g.error.as_deref()), (2, None), "{src:?}");
                play(&mut g, "g1", "f3");
                let mut want = src.clone();
                want.insert_str(head.len() + at, new);
                let end = want.trim_end().len();
                let end = if want.ends_with('\n') {
                    want.len()
                } else {
                    end
                };
                let got = g.write();
                assert_eq!(got.trim_end(), want[..end].trim_end(), "{src:?}");
                assert_eq!(Game::parse(&got).sans, ["e4", "e5", "Nf3"], "{got:?}");
                assert_eq!(Game::parse(&got).write(), got);
                g.resign();
                let lost = g.write();
                assert_eq!(lost.replace("1-0", "*"), got, "only the result");
                assert_eq!(
                    lost.matches("1-0").count(),
                    if head.is_empty() { 1 } else { 2 }
                );
            }
        }
    }

    #[test]
    fn a_finished_game_reads_back_with_its_result() {
        for result in ["1-0", "0-1", "1/2-1/2"] {
            let text = format!("[Result \"{result}\"]\n\n1. e4 e5 {result}\n");
            let g = Game::parse(&text);
            assert_eq!(g.error, None);
            assert_eq!(g.end(), Some(End::Result(result.into())));
            assert_eq!(g.write(), text);
        }
        let mut g = Game::parse("1. f3 e5 2. g4 *");
        play(&mut g, "d8", "h4");
        let again = Game::parse(&g.write());
        assert_eq!((again.error, again.result.as_deref()), (None, Some("0-1")));
        assert_eq!(
            Game::parse("[Result \"?\"]\n\n1. e4").write(),
            "[Result \"*\"]\n\n1. e4 *\n"
        );
    }
}
