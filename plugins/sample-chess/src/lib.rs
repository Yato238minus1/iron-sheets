#![deny(unsafe_code)]

mod game;
mod json;

use game::{End, Game, block, diff, new_block, promotion_roles};
use json::{field, num_at, q, str_field, string_at};
use shakmaty::{Color, File, Move, Piece, Position, Rank, Role, Square};
use std::ops::Range;
use std::sync::Mutex;

iron_sheets_plugin_sdk::export!(handle, "../plugin.toml");

const LIGHT: [&str; 4] = ["#f0d9b5", "#cdd26a", "#aec386", "#e8907f"];
const DARK: [&str; 4] = ["#b58863", "#aaa23a", "#829769", "#d0614f"];
const MAX_TITLE: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    New,
    Flip,
    Resign,
    Promote(Role),
    Cancel,
}

struct Ui {
    path: Option<String>,
    selected: Option<Square>,
    promo: Option<(Square, Square)>,
    flipped: bool,
    plies: usize,
    rows: Vec<Act>,
}

impl Ui {
    const fn new() -> Ui {
        Ui {
            path: None,
            selected: None,
            promo: None,
            flipped: false,
            plies: 0,
            rows: Vec::new(),
        }
    }
}

static UI: Mutex<Ui> = Mutex::new(Ui::new());

struct Note {
    text: String,
    version: Option<u64>,
}

fn handle(ev: &str) -> String {
    let mut ui = UI.lock().unwrap_or_else(|e| e.into_inner());
    let num = |key| field(ev, key).and_then(|at| num_at(ev, at));
    match str_field(ev, "type").as_deref() {
        Some("command") if str_field(ev, "cmd").as_deref() == Some("new") => new_game(),
        Some("pane_open") => {
            if let Some(path) = str_field(ev, "path")
                && read(&path).is_some_and(|n| block(&n.text).is_some())
            {
                ui.path = Some(path);
            }
            show(&mut ui)
        }
        Some("start") => show(&mut ui),
        Some("doc_changed") => match str_field(ev, "path") {
            Some(path) => doc_changed(&mut ui, path),
            None => "{}".into(),
        },
        Some("panel_cell") => match num("cell") {
            Some(i) => cell(&mut ui, i as usize),
            None => "{}".into(),
        },
        Some("panel_row") => match num("row").and_then(|r| ui.rows.get(r as usize).copied()) {
            Some(act) => row(&mut ui, act),
            None => "{}".into(),
        },
        _ => "{}".into(),
    }
}

fn read(path: &str) -> Option<Note> {
    let req = format!(r#"{{"type":"read_note","path":{},"live":true}}"#, q(path));
    let a = iron_sheets_plugin_sdk::request(&req)?;
    let (text, end) = string_at(&a, field(&a, "text")?)?;
    let rest = &a[end..];
    let version = field(rest, "version").and_then(|v| num_at(rest, v));
    Some(Note { text, version })
}

fn load(ui: &Ui) -> Option<(String, Note, Range<usize>, Game)> {
    let path = ui.path.clone()?;
    let note = read(&path)?;
    let r = block(&note.text)?;
    let g = Game::parse(&note.text[r.clone()]);
    Some((path, note, r, g))
}

fn show(ui: &mut Ui) -> String {
    let g = load(ui).map(|l| l.3);
    if g.is_none() {
        ui.path = None;
    }
    format!(r#"{{"pane":{}}}"#, render(ui, g.as_ref()))
}

fn doc_changed(ui: &mut Ui, path: String) -> String {
    let Some(note) = read(&path) else {
        return "{}".into();
    };
    match block(&note.text) {
        Some(r) => {
            ui.path = Some(path);
            let g = Game::parse(&note.text[r]);
            format!(r#"{{"pane":{}}}"#, render(ui, Some(&g)))
        }
        None if ui.path.as_ref() == Some(&path) => {
            ui.path = None;
            format!(r#"{{"pane":{}}}"#, render(ui, None))
        }
        None => "{}".into(),
    }
}

fn new_game() -> String {
    format!(
        r#"{{"create":{{"dir":"","name":"Chess game.md","text":{}}}}}"#,
        q(&format!("# Chess game\n\n{}", new_block()))
    )
}

fn cell(ui: &mut Ui, i: usize) -> String {
    let Some((path, note, r, g)) = load(ui) else {
        return show(ui);
    };
    match click(ui, &g, i) {
        Some(m) => commit(ui, &path, &note, r, g, |g| g.play(m)),
        None => format!(r#"{{"pane":{}}}"#, render(ui, Some(&g))),
    }
}

fn row(ui: &mut Ui, act: Act) -> String {
    if act == Act::New {
        return new_game();
    }
    let Some((path, note, r, g)) = load(ui) else {
        return show(ui);
    };
    sync(ui, &g);
    match act {
        Act::Flip => ui.flipped = !ui.flipped,
        Act::Cancel => (ui.promo, ui.selected) = (None, None),
        Act::Resign if playing(&g) => return commit(ui, &path, &note, r, g, Game::resign),
        Act::Promote(role) => {
            let m = ui.promo.and_then(|(from, to)| {
                g.moves(from, to)
                    .into_iter()
                    .find(|m| m.promotion() == Some(role))
            });
            if let Some(m) = m.filter(|_| playing(&g)) {
                return commit(ui, &path, &note, r, g, |g| g.play(m));
            }
            ui.promo = None;
        }
        _ => {}
    }
    format!(r#"{{"pane":{}}}"#, render(ui, Some(&g)))
}

fn commit(
    ui: &mut Ui,
    path: &str,
    note: &Note,
    r: Range<usize>,
    mut g: Game,
    change: impl FnOnce(&mut Game),
) -> String {
    let Some(version) = note.version else {
        return format!(
            r#"{{"toast":"Open the game note to play","open":{{"path":{}}}}}"#,
            q(path)
        );
    };
    let old = &note.text[r.clone()];
    change(&mut g);
    let (range, text) = diff(old, &g.write());
    (ui.selected, ui.promo, ui.plies) = (None, None, g.sans.len());
    format!(
        r#"{{"edits":[{{"path":{},"version":{version},"range":[{},{}],"text":{}}}],"pane":{}}}"#,
        q(path),
        r.start + range.start,
        r.start + range.end,
        q(&text),
        render(ui, Some(&g))
    )
}

fn playing(g: &Game) -> bool {
    g.error.is_none() && g.end().is_none()
}

fn sync(ui: &mut Ui, g: &Game) {
    if g.sans.len() != ui.plies {
        (ui.selected, ui.promo, ui.plies) = (None, None, g.sans.len());
    }
}

fn click(ui: &mut Ui, g: &Game, i: usize) -> Option<Move> {
    sync(ui, g);
    if !playing(g) || ui.promo.is_some() {
        return None;
    }
    let sq = square(ui.flipped, i);
    let own = g
        .pos
        .board()
        .piece_at(sq)
        .is_some_and(|p| p.color == g.pos.turn());
    match ui.selected {
        Some(from) if from != sq => {
            let moves = g.moves(from, sq);
            match moves.len() {
                0 => ui.selected = own.then_some(sq),
                1 => return Some(moves[0]),
                _ => ui.promo = Some((from, sq)),
            }
        }
        Some(_) => ui.selected = None,
        None => ui.selected = own.then_some(sq),
    }
    None
}

fn square(flipped: bool, i: usize) -> Square {
    let i = i.min(63) as u32;
    let (r, c) = (i / 8, i % 8);
    if flipped {
        Square::from_coords(File::new(7 - c), Rank::new(r))
    } else {
        Square::from_coords(File::new(c), Rank::new(7 - r))
    }
}

fn glyph(p: Piece) -> char {
    let i = match p.role {
        Role::King => 0,
        Role::Queen => 1,
        Role::Rook => 2,
        Role::Bishop => 3,
        Role::Knight => 4,
        Role::Pawn => 5,
    };
    let base = if p.color == Color::White {
        0x2654
    } else {
        0x265a
    };
    char::from_u32(base + i).unwrap_or('?')
}

fn side(c: Color) -> &'static str {
    match c {
        Color::White => "White",
        Color::Black => "Black",
    }
}

fn status(ui: &Ui, g: Option<&Game>) -> String {
    let Some(g) = g else {
        return "No game: New game starts one, or open a note with a ```chess block".into();
    };
    let t = if let Some(e) = &g.error {
        format!("Illegal move in the note: {e}")
    } else if let Some(end) = g.end() {
        match end {
            End::Mate(c) => format!("Checkmate: {} wins", side(c)),
            End::Stalemate => "Stalemate: draw".into(),
            End::Material => "Draw: insufficient material".into(),
            End::Repetition => "Draw: threefold repetition".into(),
            End::FiftyMoves => "Draw: fifty-move rule".into(),
            End::Result(r) => format!("Game over: {r}"),
        }
    } else if ui.promo.is_some() {
        "Promote to:".into()
    } else if g.pos.is_check() {
        format!("Check: {} to move", side(g.pos.turn()))
    } else {
        format!("{} to move", side(g.pos.turn()))
    };
    t.chars().take(MAX_TITLE).collect()
}

fn render(ui: &mut Ui, g: Option<&Game>) -> String {
    if !g.is_some_and(playing) {
        (ui.selected, ui.promo) = (None, None);
    }
    let targets = match (g, ui.selected) {
        (Some(g), Some(s)) => g.targets(s),
        _ => Vec::new(),
    };
    let check = g
        .filter(|g| g.pos.is_check())
        .and_then(|g| g.pos.board().king_of(g.pos.turn()));
    let last = g.and_then(|g| g.last);
    let mut cells = Vec::with_capacity(64);
    for i in 0..64 {
        let sq = square(ui.flipped, i);
        let light = (u32::from(sq.file()) + u32::from(sq.rank())) % 2 == 1;
        let shade = if check == Some(sq) {
            3
        } else if ui.selected == Some(sq) {
            2
        } else if last.is_some_and(|m| m.from() == Some(sq) || m.to() == sq) {
            1
        } else {
            0
        };
        let bg = if light { LIGHT[shade] } else { DARK[shade] };
        let piece = g.and_then(|g| g.pos.board().piece_at(sq));
        let text = piece.map(|p| glyph(p).to_string()).unwrap_or_default();
        let mark = match targets.iter().find(|t| t.0 == sq) {
            Some((_, true)) => r#","mark":"ring""#,
            Some((_, false)) => r#","mark":"dot""#,
            None => "",
        };
        cells.push(format!(
            r##"{{"text":{},"fg":"#000000","bg":"{bg}"{mark}}}"##,
            q(&text)
        ));
    }
    ui.rows = match (g, ui.promo) {
        (Some(_), Some(_)) => promotion_roles()
            .into_iter()
            .map(Act::Promote)
            .chain([Act::Cancel])
            .collect(),
        (Some(g), None) if playing(g) => vec![Act::New, Act::Flip, Act::Resign],
        (Some(_), None) => vec![Act::New, Act::Flip],
        (None, _) => vec![Act::New],
    };
    let rows: Vec<String> = ui
        .rows
        .iter()
        .map(|a| {
            let text = match a {
                Act::New => "New game",
                Act::Flip => "Flip board",
                Act::Resign => "Resign",
                Act::Promote(Role::Queen) => "Queen",
                Act::Promote(Role::Rook) => "Rook",
                Act::Promote(Role::Bishop) => "Bishop",
                Act::Promote(_) => "Knight",
                Act::Cancel => "Cancel",
            };
            format!(r#"{{"text":{}}}"#, q(text))
        })
        .collect();
    format!(
        r#"{{"id":"board","title":{},"cols":8,"cells":[{}],"rows":[{}]}}"#,
        q(&status(ui, g)),
        cells.join(","),
        rows.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> usize {
        let sq: Square = s.parse().unwrap();
        (7 - u32::from(sq.rank()) as usize) * 8 + u32::from(sq.file()) as usize
    }

    #[test]
    fn cells_map_to_squares_both_ways_round() {
        assert_eq!(square(false, 0), Square::A8);
        assert_eq!(square(false, 63), Square::H1);
        assert_eq!(square(true, 0), Square::H1);
        assert_eq!(square(true, 63), Square::A8);
        assert_eq!(square(false, at("e2")), Square::E2);
    }

    #[test]
    fn click_click_selects_moves_and_reselects() {
        let mut ui = Ui::new();
        let g = Game::parse("");
        assert_eq!(click(&mut ui, &g, at("e7")), None, "not black's turn");
        assert_eq!(ui.selected, None);
        assert_eq!(click(&mut ui, &g, at("e2")), None);
        assert_eq!(ui.selected, Some(Square::E2));
        assert_eq!(click(&mut ui, &g, at("g1")), None, "another own piece");
        assert_eq!(ui.selected, Some(Square::G1));
        assert_eq!(click(&mut ui, &g, at("g3")), None, "illegal target clears");
        assert_eq!(ui.selected, None);
        click(&mut ui, &g, at("e2"));
        let m = click(&mut ui, &g, at("e4")).unwrap();
        assert_eq!((m.from(), m.to()), (Some(Square::E2), Square::E4));
        ui.selected = None;
        click(&mut ui, &g, at("e2"));
        assert_eq!(click(&mut ui, &g, at("e2")), None);
        assert_eq!(ui.selected, None, "a second click on the piece drops it");
    }

    #[test]
    fn promotion_waits_for_a_choice_and_finished_games_ignore_clicks() {
        let mut ui = Ui::new();
        let g = Game::parse("[FEN \"8/P7/8/8/8/8/8/k6K w - - 0 1\"]\n");
        click(&mut ui, &g, at("a7"));
        assert_eq!(click(&mut ui, &g, at("a8")), None);
        assert_eq!(ui.promo, Some((Square::A7, Square::A8)));
        let pane = render(&mut ui, Some(&g));
        assert!(pane.contains(r#""title":"Promote to:""#), "{pane}");
        assert_eq!(ui.rows.len(), 5);
        let mut ui = Ui::new();
        let mate = Game::parse("1. f3 e5 2. g4 Qh4#");
        assert_eq!(click(&mut ui, &mate, at("a2")), None);
        assert_eq!(ui.selected, None);
        assert!(render(&mut ui, Some(&mate)).contains("Checkmate: Black wins"));
        assert_eq!(ui.rows, [Act::New, Act::Flip]);
        let bad = Game::parse("1. e4 Ke2");
        ui.selected = Some(Square::E7);
        let pane = render(&mut ui, Some(&bad));
        assert!(pane.contains("Illegal move in the note: 1... Ke2"));
        assert!(
            !pane.contains("mark") && ui.selected.is_none(),
            "no selection on a stopped board"
        );
    }

    fn cells(pane: &str) -> Vec<String> {
        let a = pane.find(r#""cells":["#).unwrap() + 9;
        let b = pane.find(r#"],"rows""#).unwrap();
        pane[a..b].split(r#"},{"#).map(String::from).collect()
    }

    #[test]
    fn the_board_marks_selection_targets_last_move_and_check() {
        let mut ui = Ui::new();
        let g = Game::parse("1. e4 f5 2. Qh5+");
        let pane = render(&mut ui, Some(&g));
        assert!(
            pane.starts_with(r#"{"id":"board","title":"Check: Black to move","cols":8,"cells":["#)
        );
        let cells = cells(&pane);
        assert_eq!(cells.len(), 64);
        assert!(
            cells[at("e8")].contains(DARK[3]) || cells[at("e8")].contains(LIGHT[3]),
            "{}",
            cells[at("e8")]
        );
        assert!(cells[at("h5")].contains("♕") && cells[at("h5")].contains(LIGHT[1]));
        ui.selected = Some(Square::G7);
        let pane = render(&mut ui, Some(&g));
        let cells = super::tests::cells(&pane);
        assert!(
            cells[at("g6")].contains(r#""mark":"dot""#),
            "{}",
            cells[at("g6")]
        );
        assert!(
            !cells[at("g5")].contains("mark"),
            "g5 leaves the king in check"
        );
        assert_eq!(ui.rows, [Act::New, Act::Flip, Act::Resign]);
        assert_eq!(handle(r#"{"type":"unknown"}"#), "{}");
        assert!(
            handle(r#"{"type":"command","cmd":"new","arg":"","active":null}"#)
                .contains(r#""create""#)
        );
    }
}
