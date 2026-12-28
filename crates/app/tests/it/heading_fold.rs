use super::own_editor::{H, caret, click, open, st};
use crate::common::*;
use egui::{Pos2, Rect, pos2};
use iron_sheets::command::Command;
use iron_sheets_app_core::fold::FoldOp;
use iron_sheets_core::config::ViewMode;

const NOTE: &str = "# Top\n\nintro\n\n## One\n\none a\none b\n\n### Deep\n\ndeep text\n\n## Two\n\ntwo text\n\n# End\n\nend text\n";

fn at(line: &str) -> usize {
    NOTE.find(line).expect("line")
}

fn heads(h: &mut H) -> Vec<usize> {
    let p = st(h).tabs.active_tab().expect("tab").path.clone();
    st(h).docs.get(&p).expect("doc").folds.heads().to_vec()
}

fn mode(h: &mut H, m: ViewMode) {
    st(h).commands.push(Command::SetViewMode(m));
    st(h).commands.push(Command::Fold(FoldOp::None));
    if let Some(t) = st(h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    settle(h);
}

fn block(h: &mut H, i: usize) -> Option<Rect> {
    st(h)
        .ui
        .md_preview
        .block_rects
        .iter()
        .find(|(k, _)| *k == i)
        .map(|x| x.1)
}

fn steps(h: &mut H, ms: u64) {
    let t = std::time::Instant::now();
    while t.elapsed() < std::time::Duration::from_millis(ms) {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn move_caret(h: &mut H, to: usize) {
    if let Some(t) = st(h).tabs.active_tab_mut() {
        t.pending_cursor = Some(to..to);
    }
    settle(h);
}

#[test]
fn a_heading_folds_in_source_and_live_and_unfolds_when_the_caret_enters() {
    let fx = Fx::new();
    let mut h = open(&fx, "Fold.md", NOTE, true);
    for m in [ViewMode::Source, ViewMode::Live] {
        mode(&mut h, m);
        let x = caret(&mut h, at("intro")).left() - 7.0;
        let two = caret(&mut h, at("## Two")).top();
        let one = caret(&mut h, at("## One")).center().y;
        click(&mut h, pos2(x, one));
        settle(&mut h);
        shot(&mut h, &format!("heading_fold_{m:?}"));
        assert_eq!(
            heads(&mut h),
            vec![at("## One")],
            "{m:?}: the toggle folds ## One"
        );
        assert_eq!(
            super::own_editor::sel(&mut h).0,
            0..0,
            "{m:?}: the click is not a caret click"
        );
        let row = caret(&mut h, at("intro")).height();
        let moved = two - caret(&mut h, at("## Two")).top();
        assert!(
            moved > 4.0 * row,
            "{m:?}: ## Two moved up by {moved} (row {row})"
        );
        assert!(
            caret(&mut h, at("## Two")).top() - caret(&mut h, at("## One")).top() < 2.5 * row,
            "{m:?}: ## Two follows the folded heading"
        );
        move_caret(&mut h, at("deep text"));
        assert!(heads(&mut h).is_empty(), "{m:?}: the caret inside unfolds");
        assert!((caret(&mut h, at("## Two")).top() - two).abs() < 1.0);
    }
}

#[test]
fn a_heading_folds_in_the_preview() {
    let fx = Fx::new();
    let mut h = open(&fx, "Fold.md", NOTE, true);
    mode(&mut h, ViewMode::Preview);
    let (one, two) = (
        block(&mut h, 2).expect("## One"),
        block(&mut h, 6).expect("## Two"),
    );
    let toggle = Pos2::new(one.left() - 11.0, one.top() + 6.0);
    click(&mut h, toggle);
    settle(&mut h);
    shot(&mut h, "heading_fold_preview");
    assert_eq!(heads(&mut h), vec![at("## One")]);
    assert!(
        block(&mut h, 3).is_none(),
        "the section's paragraph is hidden"
    );
    let moved = block(&mut h, 6).expect("## Two still painted");
    assert!(moved.top() < two.top() - 40.0, "{moved:?} vs {two:?}");
    assert!(moved.top() > one.bottom() - 1.0);
    click(&mut h, toggle);
    settle(&mut h);
    assert!(heads(&mut h).is_empty(), "clicking again unfolds");
}

#[test]
fn palette_commands_fold_all_and_split_scroll_sync_lands_on_the_line() {
    let fx = Fx::new();
    let filler: String = (0..120).map(|i| format!("line {i}\n\n")).collect();
    let text = format!("# A\n\n{filler}## B\n\nb text\n\n## C\n\n{filler}## D\n\nd text\n");
    let mut h = open(&fx, "Long.md", &text, true);
    st(&mut h).commands.push(Command::Fold(FoldOp::All));
    settle(&mut h);
    assert_eq!(heads(&mut h).len(), 4, "every heading with a body folds");
    st(&mut h).commands.push(Command::Fold(FoldOp::None));
    settle(&mut h);
    assert!(heads(&mut h).is_empty());
    let c = text.find("## C").expect("C");
    move_caret(&mut h, c);
    st(&mut h).commands.push(Command::Fold(FoldOp::Caret));
    settle(&mut h);
    assert_eq!(heads(&mut h), vec![c], "toggle at caret folds ## C");
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    steps(&mut h, 700);
    let d = text.find("## D").expect("D");
    move_caret(&mut h, 0);
    steps(&mut h, 300);
    h.event(egui::Event::PointerMoved(pos2(450.0, 400.0)));
    for _ in 0..8 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -1500.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        steps(&mut h, 250);
    }
    steps(&mut h, 500);
    shot(&mut h, "heading_fold_split_sync");
    assert_eq!(heads(&mut h), vec![c], "## D is not inside the fold");
    assert!(
        block(&mut h, 243).is_none(),
        "the folded section is not painted"
    );
    let ed = caret(&mut h, d);
    assert!(
        ed.top() > 0.0 && ed.bottom() < 720.0,
        "editor shows ## D at {ed:?}"
    );
    let r = block(&mut h, 244).expect("the preview shows ## D");
    assert!(
        r.top() > 0.0 && r.bottom() < 720.0,
        "preview shows ## D at {r:?}"
    );
}

#[test]
fn a_setext_heading_folds_in_every_view() {
    let fx = Fx::new();
    let note = "Größe\n===\n\neins\n\nKlein\n---\n\nzwei\n\n# Ende\n\ndrei\n";
    let mut h = open(&fx, "Setext.md", note, true);
    for m in [ViewMode::Source, ViewMode::Live, ViewMode::Preview] {
        mode(&mut h, m);
        if m == ViewMode::Preview {
            let y = block(&mut h, 0).expect("heading").center().y;
            let x = block(&mut h, 0).expect("heading").left() - 11.0;
            click(&mut h, pos2(x, y));
        } else {
            let r = caret(&mut h, 0);
            click(&mut h, pos2(r.left() - 7.0, r.center().y));
        }
        assert_eq!(heads(&mut h), vec![0], "{m:?}: the toggle folds the title");
        steps(&mut h, 300);
        shot(&mut h, &format!("def2-setext-fold-{m:?}"));
    }
}
