use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::zobrist::Zobrist64;
use shakmaty::{CastlingMode, Chess, Color, EnPassantMode, Move, Position, Role, Square};
use std::ops::Range;

pub const FENCE: &str = "```chess";
const WRAP: usize = 80;

pub struct Game {
    pub headers: Vec<(String, String)>,
    pub sans: Vec<String>,
    pub pos: Chess,
    pub last: Option<Move>,
    pub error: Option<String>,
    pub result: Option<String>,
    start_black: bool,
    hashes: Vec<Zobrist64>,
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

fn tokens(movetext: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut brace, mut start) = (0usize, false, None);
    let bytes = movetext.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let sep =
            brace || depth > 0 || c.is_ascii_whitespace() || matches!(c, b'{' | b'(' | b')' | b';');
        if sep {
            if let Some(s) = start.take() {
                out.push(&movetext[s..i]);
            }
            match c {
                b'{' if depth == 0 => brace = true,
                b'}' if brace => brace = false,
                b'(' if !brace => depth += 1,
                b')' if !brace => depth = depth.saturating_sub(1),
                b';' if !brace && depth == 0 => {
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                }
                _ => {}
            }
        } else if start.is_none() {
            start = Some(i);
        }
        i += 1;
    }
    if let Some(s) = start {
        out.push(&movetext[s..]);
    }
    out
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
        let mut headers = Vec::new();
        let mut movetext = String::new();
        for line in pgn.lines() {
            match header(line.trim()) {
                Some(h) if movetext.trim().is_empty() => headers.push(h),
                _ => {
                    movetext.push_str(line);
                    movetext.push('\n');
                }
            }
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
            result: get("Result").filter(|r| r != "*"),
            headers,
            sans: Vec::new(),
            start_black: start.turn() == Color::Black,
            hashes: vec![start.zobrist_hash(EnPassantMode::Legal)],
            pos: start,
            last: None,
            error,
        };
        if g.error.is_some() {
            return g;
        }
        for tok in tokens(&movetext) {
            let san = tok
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start_matches('.');
            if san.is_empty() || san.starts_with('$') {
                continue;
            }
            if matches!(san, "1-0" | "0-1" | "1/2-1/2" | "*") {
                if san != "*" {
                    g.result = Some(san.to_string());
                }
                break;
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
        }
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
        let result = self.result.as_deref().unwrap_or("*");
        let mut out = String::new();
        let mut has_result = false;
        for (k, v) in &self.headers {
            let v = if k == "Result" {
                has_result = true;
                result
            } else {
                v
            };
            let v = v.replace('\\', "\\\\").replace('"', "\\\"");
            out.push_str(&format!("[{k} \"{v}\"]\n"));
        }
        if !has_result {
            out.push_str(&format!("[Result \"{result}\"]\n"));
        }
        out.push('\n');
        let mut line = String::new();
        let mut words = Vec::new();
        let mut n = self.start_fullmoves();
        let mut black = self.start_black;
        for (i, san) in self.sans.iter().enumerate() {
            match (black, i) {
                (false, _) => words.push(format!("{n}. {san}")),
                (true, 0) => words.push(format!("{n}... {san}")),
                (true, _) => words.push(san.clone()),
            }
            if black {
                n += 1;
            }
            black = !black;
        }
        words.push(result.to_string());
        for w in words {
            if !line.is_empty() && line.len() + 1 + w.len() > WRAP {
                out.push_str(&line);
                out.push('\n');
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&w);
        }
        out.push_str(&line);
        out.push('\n');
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
    fn lenient_movetext_is_read_and_written_canonically() {
        let g = Game::parse("1.e4 {best by test} e5 (1... c5 2. Nf3) 2.Nf3 $1 ; comment\n Nc6");
        assert_eq!(g.error, None);
        assert_eq!(g.sans, ["e4", "e5", "Nf3", "Nc6"]);
        assert_eq!(g.write(), "[Result \"*\"]\n\n1. e4 e5 2. Nf3 Nc6 *\n");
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
        assert!(g.write().contains("[Result \"0-1\"]"));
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
}
