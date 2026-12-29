use crate::docs::Doc;
use crate::editor::buffer::LineIndex;
use crate::tabs::Tab;
use iron_sheets_core::config::SyncAlign;
pub use iron_sheets_core::scrollsync::ScrollMap;
use std::ops::Range;

#[derive(Debug, Clone, Default)]
pub struct PaneScroll {
    pub offset: f32,
    pub viewport_h: f32,
    pub content_h: f32,
    pub force: Option<f32>,
    pub user_scrolled: bool,
    pub touched: bool,
    pub input: bool,
    pub map: ScrollMap,
    pub last_offset: f32,
    pub follow: Option<Follow>,
    pub anchor: Option<f32>,
    pub anchor_moved: bool,
    pub x: f32,
    pub force_x: Option<f32>,
    pub blocks_x: Vec<(u32, f32)>,
    pub shown: f32,
    pub clamped: bool,
    pub restore_line: Option<f32>,
    pub restore_y: f32,
    pub paged: bool,
    pub part: Part,
    pub hold: bool,
    pub lead: f32,
    pub lead_at: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Follow {
    Top,
    Bottom,
    Line(f32),
    Anchor { line: f32, frac: f32 },
    Fraction(f32),
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Part {
    #[default]
    Whole,
    Between(f32, f32),
    Nowhere,
}

impl PaneScroll {
    pub fn shows_part(&self) -> bool {
        match self.part {
            Part::Between(from, to) => from < self.offset + self.viewport_h && to > self.offset,
            Part::Whole => true,
            Part::Nowhere => false,
        }
    }

    pub fn restore(&mut self, line: f32) {
        self.restore_line = Some(line);
        self.restore_y = f32::NAN;
    }

    pub fn hold_restored_line(&mut self, user_input: bool) -> bool {
        if user_input {
            self.restore_line = None;
        }
        let Some(line) = self.restore_line.filter(|_| !self.map.is_empty()) else {
            return false;
        };
        let y = self.map.y_for_line(line).max(0.0);
        if (y - self.restore_y).abs() <= 0.5 {
            return false;
        }
        self.restore_y = y;
        self.follow = None;
        self.force = Some(y);
        true
    }

    pub fn max_offset(&self) -> f32 {
        (self.content_h - self.viewport_h).max(0.0)
    }

    fn ends(&self, max_offset: f32) -> (f32, f32) {
        let Part::Between(from, to) = self.part else {
            return (0.0, max_offset);
        };
        let top = from.clamp(0.0, max_offset);
        (top, (to - self.viewport_h).clamp(top, max_offset))
    }

    pub fn follow_offset(&self, follow: Follow, max_offset: f32) -> f32 {
        let (top, bottom) = self.ends(max_offset);
        let y = match follow {
            Follow::Top => top,
            Follow::Bottom => bottom,
            Follow::Line(l) => y_at(&self.map, l),
            Follow::Anchor { line, frac } => y_at(&self.map, line) - frac * self.viewport_h,
            Follow::Fraction(f) => f * max_offset,
        };
        y.clamp(top, bottom)
    }

    pub fn refollow(&mut self, max_offset: f32) -> Option<f32> {
        let fits = self.paged && self.part != Part::Nowhere && !self.map.is_empty();
        let follow = self.follow.filter(|_| fits)?;
        let y = self.follow_offset(follow, max_offset);
        self.lead_at = y;
        Some((y + self.lead).clamp(0.0, max_offset))
    }

    pub fn reveal(&mut self, y: f32, frac: f32) -> bool {
        if self.viewport_h <= 0.0 || self.part == Part::Nowhere {
            return false;
        }
        let at = self.force.unwrap_or(self.offset);
        let below = at + self.viewport_h - ROW.min(self.viewport_h / 4.0);
        let target = (y - frac * self.viewport_h).clamp(0.0, self.max_offset());
        if (at..=below).contains(&y) || (target - at).abs() <= EDGE {
            return false;
        }
        self.lead_at = at - self.lead;
        self.lead = target - self.lead_at;
        self.force = Some(target);
        true
    }

    fn settle_lead(&mut self, from: f32, to: f32) {
        let moved = (to - from).abs();
        let (top, bottom) = self.ends(self.max_offset());
        let room = if to > from { bottom - from } else { from - top };
        let near = if room > moved {
            1.0 - moved / room
        } else {
            0.0
        };
        let size = self.lead.abs();
        let size = (size * near).min(size - moved * 0.5).max(0.0);
        self.lead = size.copysign(self.lead);
    }
}

pub type PageSpot = (usize, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageLine {
    pub line: f32,
    pub last: f32,
    pub from: PageSpot,
    pub to: PageSpot,
    pub flow: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PageLines {
    copies: Vec<Vec<PageLine>>,
    copy: usize,
    whole: bool,
    count: usize,
    version: u64,
    revision: u64,
}

impl PageLines {
    pub fn new(lines: Vec<PageLine>, count: usize, version: u64, revision: u64) -> PageLines {
        PageLines {
            copies: vec![lines],
            copy: 0,
            whole: true,
            count,
            version,
            revision,
        }
    }

    pub fn part(self, copies: Vec<Vec<PageLine>>, copy: usize) -> PageLines {
        PageLines {
            copy: copy.min(copies.len().saturating_sub(1)),
            copies,
            whole: false,
            ..self
        }
    }

    pub fn copy(&self) -> usize {
        self.copy
    }

    fn lines(&self) -> &[PageLine] {
        self.copies.get(self.copy).map_or(&[], Vec::as_slice)
    }

    pub fn choose(&mut self, shown: Range<f32>, y: impl Fn(PageSpot) -> Option<f32>) -> bool {
        let seen = |lines: &Vec<PageLine>| {
            let ends = between(lines, &y);
            ends.is_some_and(|(from, to)| from < shown.end && to > shown.start)
        };
        if self.copies.len() < 2 || self.copies.get(self.copy).is_some_and(seen) {
            return false;
        }
        let Some(copy) = self.copies.iter().position(seen) else {
            return false;
        };
        self.copy = copy;
        self.revision += 1;
        true
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn follow_edits(&mut self, doc: &Doc, pane: &mut PaneScroll) {
        if self.version == doc.version {
            return;
        }
        let since = std::mem::replace(&mut self.version, doc.version);
        let index;
        let lines = match doc.current_lines() {
            Some(l) => l,
            None => {
                index = LineIndex::new(&doc.text);
                &index
            }
        };
        let was = std::mem::replace(&mut self.count, lines.lines());
        if was == self.count {
            return;
        }
        self.revision += 1;
        let Some(changed) = doc.changed_since(since) else {
            return;
        };
        let first = lines.line_of(changed.start);
        let whole = lines.start_of(first) == changed.start;
        let kept = first as f32 - if whole { 1.0 } else { 0.0 };
        let end = lines.line_of(changed.end) as f32;
        let by = self.count as f32 - was as f32;
        let moved = |l: f32| {
            let row = l.floor();
            if row <= kept {
                l
            } else if row >= end - by {
                l + by
            } else {
                l.min(end)
            }
        };
        for l in self.copies.iter_mut().flatten() {
            l.line = moved(l.line);
            l.last = moved(l.last).max(l.line);
        }
        if let Some(Follow::Line(line) | Follow::Anchor { line, .. }) = &mut pane.follow {
            *line = moved(*line);
        }
    }

    pub fn fit(&self, pane: &mut PaneScroll, total_h: f32, y: impl Fn(PageSpot) -> Option<f32>) {
        let ends = between(self.lines(), &y);
        pane.part = match ends {
            _ if self.whole => Part::Whole,
            Some((from, to)) => Part::Between(from, to),
            None => Part::Nowhere,
        };
        let (from, to) = ends.filter(|_| !self.whole).unwrap_or((0.0, total_h));
        pane.map = self.map(from, to, y);
    }

    fn map(&self, start: f32, end_y: f32, y: impl Fn(PageSpot) -> Option<f32>) -> ScrollMap {
        let mut pts = vec![(0.0, start)];
        let mut last = 0.0;
        let count = self.count as f32;
        let mut flow = self.lines().iter().filter(|l| l.flow).peekable();
        while let Some(l) = flow.next() {
            let (Some(from), Some(to)) = (y(l.from), y(l.to)) else {
                continue;
            };
            if l.line > last {
                last = l.line;
                pts.push((last, from));
            }
            let end = l.last + 1.0;
            if end > last && end < flow.peek().map_or(count, |n| n.line) {
                last = end;
                pts.push((last, to));
            }
        }
        pts.push((count.max(last + 1.0), end_y));
        ScrollMap::from_points(pts)
    }

    pub fn place(&self, line: f32, map: &ScrollMap, y: impl Fn(PageSpot) -> Option<f32>) -> f32 {
        let row = line.floor();
        let lines = self.lines();
        let i = lines.partition_point(|l| l.line <= row);
        let own = i.checked_sub(1).map(|i| lines[i]);
        own.filter(|l| row <= l.last)
            .and_then(|l| {
                let (from, to) = (y(l.from)?, y(l.to)?);
                Some(from + (to - from) * (line - l.line) / (l.last + 1.0 - l.line))
            })
            .or_else(|| {
                let prev = lines[..i].iter().rfind(|l| l.flow)?;
                let next = lines[i..].iter().find(|l| l.flow)?;
                (row > prev.last && prev.to.0 < next.from.0)
                    .then(|| y(prev.to))
                    .flatten()
            })
            .unwrap_or_else(|| map.y_for_line(line))
    }
}

fn between(lines: &[PageLine], y: impl Fn(PageSpot) -> Option<f32>) -> Option<(f32, f32)> {
    let mut flow = lines.iter().filter(|l| l.flow);
    let first = flow.next()?;
    let last = flow.next_back().unwrap_or(first);
    Some((y(first.from)?, y(last.to)?))
}

const EDGE: f32 = 0.5;
const ROW: f32 = 32.0;

fn pad(map: &ScrollMap) -> (f32, f32) {
    (
        map.line_for_y(f32::NEG_INFINITY),
        map.y_for_line(f32::NEG_INFINITY),
    )
}

fn line_at(map: &ScrollMap, y: f32) -> f32 {
    let (l0, y0) = pad(map);
    if y0 > 0.0 && y < y0 {
        l0 - (y0 - y.max(0.0)) / y0
    } else {
        map.line_for_y(y)
    }
}

fn y_at(map: &ScrollMap, line: f32) -> f32 {
    let (l0, y0) = pad(map);
    if line < l0 {
        y0 * (1.0 - (l0 - line)).max(0.0)
    } else {
        map.y_for_line(line)
    }
}

fn drive_top(a: &PaneScroll, b: &PaneScroll) -> Follow {
    let max_a = a.max_offset();
    if a.shown <= EDGE {
        Follow::Top
    } else if max_a > 0.0 && a.shown >= max_a - EDGE {
        Follow::Bottom
    } else if a.map.is_empty() || b.map.is_empty() {
        Follow::Fraction(if max_a > 0.0 { a.shown / max_a } else { 0.0 })
    } else {
        Follow::Line(line_at(&a.map, a.shown))
    }
}

fn aim(a: &PaneScroll, b: &PaneScroll, at: f32, frac: f32) -> f32 {
    let line = line_at(&a.map, at + frac * a.viewport_h);
    let (top, bottom) = b.ends(b.max_offset());
    (y_at(&b.map, line) - frac * b.viewport_h).clamp(top, bottom)
}

fn drive_paged(a: &mut PaneScroll, b: &mut PaneScroll, frac: f32) {
    let max_b = b.max_offset();
    let ((top_a, mut end_a), (top_b, end_b)) = (a.ends(a.max_offset()), b.ends(max_b));
    if let Part::Between(_, to) = a.part
        && end_a - top_a <= EDGE
    {
        end_a = to.max(top_a);
    }
    if a.paged {
        a.settle_lead(a.lead_at + a.lead, a.shown);
        if a.shown <= top_a + EDGE || a.shown >= end_a - EDGE {
            a.lead = 0.0;
        }
        a.lead_at = a.shown - a.lead;
    }
    let at = a.shown - a.lead;
    let (y, follow) = if at <= top_a + EDGE {
        (top_b, Follow::Top)
    } else if at >= end_a - EDGE {
        (end_b, Follow::Bottom)
    } else {
        let ease = a.viewport_h.min((end_a - top_a) / 2.0).max(EDGE);
        let start = (aim(a, b, top_a, frac) - top_b) * (1.0 - (at - top_a) / ease).max(0.0);
        let end = (end_b - aim(a, b, end_a, frac)) * (1.0 - (end_a - at) / ease).max(0.0);
        let y = (aim(a, b, at, frac) - start + end).clamp(top_b, end_b);
        let line = line_at(&b.map, y + frac * b.viewport_h);
        let follow = if frac > 0.0 {
            Follow::Anchor { line, frac }
        } else {
            Follow::Line(line)
        };
        (y, follow)
    };
    b.follow = Some(follow);
    if b.hold {
        b.lead = b.shown - y;
        b.lead_at = y;
        return;
    }
    if b.paged {
        b.settle_lead(b.lead_at, y);
        if matches!(follow, Follow::Top | Follow::Bottom) {
            b.lead = 0.0;
        }
        b.lead_at = y;
    }
    b.force = Some((y + b.lead).clamp(0.0, max_b));
}

fn drive(a: &mut PaneScroll, b: &mut PaneScroll, align: SyncAlign) {
    if a.part == Part::Nowhere || b.part == Part::Nowhere {
        return;
    }
    if (a.paged || b.paged) && !a.map.is_empty() && !b.map.is_empty() {
        match align {
            SyncAlign::Top => return drive_paged(a, b, 0.0),
            SyncAlign::Bottom => return drive_paged(a, b, 1.0),
            SyncAlign::Caret => {}
        }
    }
    (a.lead, b.lead) = (0.0, 0.0);
    let (max_a, max_b) = (a.max_offset(), b.max_offset());
    let follow = match align {
        SyncAlign::Top => drive_top(a, b),
        SyncAlign::Bottom => match drive_top(a, b) {
            Follow::Line(_) => Follow::Anchor {
                line: line_at(&a.map, a.shown + a.viewport_h),
                frac: 1.0,
            },
            f => f,
        },
        SyncAlign::Caret => {
            if a.map.is_empty() || b.map.is_empty() {
                drive_top(a, b)
            } else if let Some(anchor) = a.anchor {
                let anchor = (a.offset + anchor - a.shown).clamp(0.0, a.viewport_h.max(0.0));
                if a.shown <= EDGE && anchor <= EDGE {
                    Follow::Top
                } else if max_a > 0.0 && a.shown >= max_a - EDGE && anchor >= a.viewport_h - EDGE {
                    Follow::Bottom
                } else {
                    let frac = if a.viewport_h > 0.0 {
                        (anchor / a.viewport_h).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    Follow::Anchor {
                        line: line_at(&a.map, a.shown + anchor),
                        frac,
                    }
                }
            } else {
                drive_top(a, b)
            }
        }
    };
    b.follow = Some(follow);
    b.force = Some(b.follow_offset(follow, max_b));
}

pub fn sync(tab: &mut Tab, enabled: bool, align: SyncAlign) {
    let resync = std::mem::take(&mut tab.resync) && enabled;
    let caret = align == SyncAlign::Caret;
    if !enabled {
        tab.preview_scroll.lead = 0.0;
    }
    let (e, p) = (&mut tab.editor_scroll, &mut tab.preview_scroll);
    let e_moved = e.user_scrolled || (caret && e.anchor_moved);
    let p_moved = p.user_scrolled || (caret && p.anchor_moved);
    if resync && !e_moved && !p_moved {
        drive(e, p, align);
    }
    let stale = |f: Option<Follow>| matches!(f, Some(Follow::Fraction(_)));
    let settled = |s: &PaneScroll| !s.map.is_empty() && s.force.is_none();
    if enabled && !e_moved && !p_moved && settled(e) && settled(p) {
        if stale(p.follow) {
            drive(e, p, align);
        } else if stale(e.follow) {
            drive(p, e, align);
        }
    }
    let line = matches!(p.follow, Some(Follow::Line(_) | Follow::Anchor { .. }));
    let at_end = e.max_offset() > 0.0 && e.shown >= e.max_offset() - EDGE;
    let may_end = p.paged && line && at_end && !caret;
    if enabled && !e_moved && !p_moved && may_end && settled(e) {
        drive(e, p, align);
    }
    if e_moved {
        e.follow = None;
    }
    if p_moved {
        p.follow = None;
    }
    if enabled {
        if p_moved && !e_moved {
            drive(p, e, align);
        } else if e_moved {
            drive(e, p, align);
        }
    }
    e.user_scrolled = false;
    p.user_scrolled = false;
    e.anchor_moved = false;
    p.anchor_moved = false;
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_restored_line_holds_while_the_map_settles_until_the_user_acts() {
        let mut p = PaneScroll::default();
        p.restore(10.0);
        assert!(!p.hold_restored_line(false), "no map yet");
        p.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 1000.0)]);
        assert!(p.hold_restored_line(false));
        assert_eq!(p.force, Some(100.0));
        p.force = None;
        assert!(!p.hold_restored_line(false), "same target: no new force");
        p.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 2000.0)]);
        assert!(p.hold_restored_line(false));
        assert_eq!(p.force, Some(200.0));
        p.force = None;
        p.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 3000.0)]);
        assert!(!p.hold_restored_line(true), "user input ends it");
        assert_eq!((p.force, p.restore_line), (None, None));
    }

    use super::*;

    fn pane(content: f32, viewport: f32, pts: Vec<(f32, f32)>) -> PaneScroll {
        PaneScroll {
            content_h: content,
            viewport_h: viewport,
            map: ScrollMap::from_points(pts),
            ..Default::default()
        }
    }

    fn tab() -> Tab {
        let mut t = Tab::new(1, "a.md".into());
        t.editor_scroll = pane(
            2000.0,
            400.0,
            (0..100).map(|l| (l as f32, l as f32 * 20.0)).collect(),
        );
        t.preview_scroll = pane(
            3300.0,
            600.0,
            (0..100).map(|l| (l as f32, l as f32 * 30.0)).collect(),
        );
        t
    }

    #[test]
    fn enabling_sync_moves_the_preview_to_the_editor_once() {
        let mut t = tab();
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        t.resync = true;
        sync(&mut t, true, SyncAlign::Top);
        assert!(
            (t.preview_scroll.force.unwrap() - 600.0).abs() < 0.01,
            "preview follows the editor's line 20"
        );
        assert_eq!(
            t.preview_scroll.follow,
            Some(Follow::Line(20.0)),
            "and keeps following while its layout settles"
        );
        assert!(!t.resync, "only once");
        t.preview_scroll.force = None;
        sync(&mut t, true, SyncAlign::Top);
        assert!(t.preview_scroll.force.is_none());
    }

    #[test]
    fn scrolling_the_preview_while_sync_is_enabled_wins() {
        let mut t = tab();
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        t.preview_scroll.offset = 90.0;
        t.preview_scroll.shown = 90.0;
        t.preview_scroll.user_scrolled = true;
        t.resync = true;
        sync(&mut t, true, SyncAlign::Top);
        assert!(t.preview_scroll.force.is_none() && t.editor_scroll.force.is_some());
        assert!(!t.resync);
    }

    #[test]
    fn a_fraction_follow_from_before_the_maps_becomes_a_line_follow() {
        let mut t = tab();
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        t.preview_scroll.follow = Some(Follow::Fraction(0.25));
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(t.preview_scroll.follow, Some(Follow::Line(20.0)));
        assert!((t.preview_scroll.force.unwrap_or(0.0) - 600.0).abs() < 0.01);
        t.preview_scroll.force = None;
        t.editor_scroll.map = ScrollMap::default();
        t.preview_scroll.follow = Some(Follow::Fraction(0.25));
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(
            t.preview_scroll.follow,
            Some(Follow::Fraction(0.25)),
            "no map yet"
        );
        sync(&mut t, false, SyncAlign::Top);
        assert!(t.preview_scroll.force.is_none(), "sync off");
    }

    #[test]
    fn a_fraction_follow_waits_for_a_pending_editor_force() {
        let mut t = tab();
        t.editor_scroll.force = Some(400.0);
        t.preview_scroll.follow = Some(Follow::Fraction(0.25));
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(t.preview_scroll.follow, Some(Follow::Fraction(0.25)));
        t.editor_scroll.force = None;
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(t.preview_scroll.follow, Some(Follow::Line(20.0)));
    }

    #[test]
    fn editor_drives_preview() {
        let mut t = tab();
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Top);
        assert!((t.preview_scroll.force.unwrap() - 600.0).abs() < 0.01);
        assert!(t.editor_scroll.force.is_none());
        assert!(!t.editor_scroll.user_scrolled);
    }

    #[test]
    fn an_offset_inside_the_top_pad_maps_proportionally() {
        let mut t = tab();
        t.editor_scroll.map = ScrollMap::from_points(
            (0..100)
                .map(|l| (l as f32, 100.0 + l as f32 * 20.0))
                .collect(),
        );
        t.preview_scroll.map = ScrollMap::from_points(
            (0..100)
                .map(|l| (l as f32, 60.0 + l as f32 * 30.0))
                .collect(),
        );
        t.editor_scroll.offset = 50.0;
        t.editor_scroll.shown = 50.0;
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Top);
        assert!((t.preview_scroll.force.unwrap() - 30.0).abs() < 0.01);
        t.preview_scroll.force = None;
        t.preview_scroll.offset = 15.0;
        t.preview_scroll.shown = 15.0;
        t.preview_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Top);
        assert!((t.editor_scroll.force.unwrap() - 25.0).abs() < 0.01);
        t.editor_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (99.0, 1980.0)]);
        sync_from_editor(&mut t, 0.0 + 10.0);
        assert!(
            (t.preview_scroll.force.unwrap() - 75.0).abs() < 0.01,
            "below the pad: line 0.5"
        );
    }

    fn sync_from_editor(t: &mut Tab, y: f32) {
        t.editor_scroll.offset = y;
        t.editor_scroll.shown = y;
        t.editor_scroll.user_scrolled = true;
        sync(t, true, SyncAlign::Top);
    }

    #[test]
    fn preview_drives_editor() {
        let mut t = tab();
        t.preview_scroll.offset = 900.0;
        t.preview_scroll.shown = 900.0;
        t.preview_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Top);
        assert!((t.editor_scroll.force.unwrap() - 600.0).abs() < 0.01);
        assert!(t.preview_scroll.force.is_none());
    }

    #[test]
    fn snaps_top_and_bottom() {
        let mut t = tab();
        t.editor_scroll.offset = 0.0;
        t.editor_scroll.shown = 0.0;
        t.editor_scroll.user_scrolled = true;
        t.preview_scroll.offset = 700.0;
        t.preview_scroll.shown = 700.0;
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(t.preview_scroll.force, Some(0.0));
        let mut t = tab();
        t.editor_scroll.offset = 1600.0;
        t.editor_scroll.shown = 1600.0;
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(t.preview_scroll.force, Some(2700.0));
    }

    #[test]
    fn no_feedback_and_disabled() {
        let mut t = tab();
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        t.preview_scroll.offset = 600.0;
        t.preview_scroll.shown = 600.0;
        sync(&mut t, true, SyncAlign::Top);
        assert!(t.editor_scroll.force.is_none() && t.preview_scroll.force.is_none());
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, false, SyncAlign::Top);
        assert!(t.preview_scroll.force.is_none());
        assert!(!t.editor_scroll.user_scrolled);
    }

    #[test]
    fn proportional_fallback_without_map() {
        let mut t = tab();
        t.preview_scroll.map = ScrollMap::default();
        t.editor_scroll.offset = 800.0;
        t.editor_scroll.shown = 800.0;
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Top);
        assert!((t.preview_scroll.force.unwrap() - 1350.0).abs() < 0.01);
    }

    #[test]
    fn follower_remembers_its_target_and_survives_a_map_change() {
        let mut t = tab();
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Top);
        let f = t.preview_scroll.follow.expect("follow set");
        assert!(matches!(f, Follow::Line(l) if (l - 20.0).abs() < 0.01));
        t.preview_scroll.map =
            ScrollMap::from_points((0..100).map(|l| (l as f32, l as f32 * 40.0)).collect());
        t.preview_scroll.content_h = 4400.0;
        let max = t.preview_scroll.max_offset();
        assert!((t.preview_scroll.follow_offset(f, max) - 800.0).abs() < 0.01);
        t.preview_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Top);
        assert!(t.preview_scroll.follow.is_none());
    }

    #[test]
    fn edges_follow_the_scroll_range() {
        let mut t = tab();
        t.editor_scroll.offset = 1600.0;
        t.editor_scroll.shown = 1600.0;
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(t.preview_scroll.follow, Some(Follow::Bottom));
        assert_eq!(
            t.preview_scroll.follow_offset(Follow::Bottom, 3000.0),
            3000.0
        );
    }

    #[test]
    fn follower_is_monotonic_and_exact_over_a_scale_change() {
        let mut t = Tab::new(1, "a.md".into());
        t.editor_scroll = pane(
            2000.0,
            400.0,
            (0..100).map(|l| (l as f32, l as f32 * 20.0)).collect(),
        );
        let mut pts = Vec::new();
        for l in 0..100 {
            let y = if l <= 50 {
                l as f32 * 10.0
            } else {
                500.0 + 190.0 + (l - 51) as f32 * 10.0
            };
            pts.push((l as f32, y));
        }
        t.preview_scroll = pane(1700.0, 400.0, pts);
        let mut prev = 0.0f32;
        for k in 0..160 {
            t.editor_scroll.offset = 700.0 + k as f32 * 2.0;
            t.editor_scroll.shown = 700.0 + k as f32 * 2.0;
            t.editor_scroll.user_scrolled = true;
            sync(&mut t, true, SyncAlign::Top);
            let y = t.preview_scroll.force.expect("force");
            let want = t
                .preview_scroll
                .map
                .y_for_line(t.editor_scroll.map.line_for_y(t.editor_scroll.offset));
            assert!((y - want).abs() < 1e-3);
            assert!(y >= prev, "monotonic");
            prev = y;
        }
    }

    #[test]
    fn caret_align_matches_viewport_fraction_across_viewports() {
        let mut t = tab();
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        t.editor_scroll.anchor = Some(100.0);
        t.editor_scroll.anchor_moved = true;
        sync(&mut t, true, SyncAlign::Caret);
        let force = t.preview_scroll.force.expect("preview force");
        assert!(
            (force - 600.0).abs() < 0.01,
            "line 25 at y=750 - 0.25*600 = 600, got {force}"
        );
        assert_eq!(
            t.preview_scroll.follow,
            Some(Follow::Anchor {
                line: 25.0,
                frac: 0.25
            })
        );
        t.preview_scroll.map =
            ScrollMap::from_points((0..100).map(|l| (l as f32, l as f32 * 40.0)).collect());
        t.preview_scroll.content_h = 4400.0;
        let max = t.preview_scroll.max_offset();
        let recomputed = t
            .preview_scroll
            .follow_offset(t.preview_scroll.follow.unwrap(), max);
        assert!((recomputed - (1000.0 - 150.0)).abs() < 0.01);
    }

    #[test]
    fn caret_align_clamps_to_bounds_and_preserves_top_mode() {
        let mut t = tab();
        t.editor_scroll.offset = 0.0;
        t.editor_scroll.shown = 0.0;
        t.editor_scroll.anchor = Some(100.0);
        t.editor_scroll.anchor_moved = true;
        sync(&mut t, true, SyncAlign::Caret);
        assert_eq!(t.preview_scroll.force, Some(0.0));

        let mut t = tab();
        t.editor_scroll.offset = 1600.0;
        t.editor_scroll.shown = 1600.0;
        t.editor_scroll.anchor = Some(300.0);
        t.editor_scroll.anchor_moved = true;
        sync(&mut t, true, SyncAlign::Caret);
        let force = t.preview_scroll.force.expect("force near bottom");
        assert!(
            (force - 2400.0).abs() < 0.01,
            "line 95 at y=2850 - 0.75*600 = 2400, got {force}"
        );

        let mut t = tab();
        t.editor_scroll.offset = 1600.0;
        t.editor_scroll.shown = 1600.0;
        t.editor_scroll.anchor = Some(400.0);
        t.editor_scroll.anchor_moved = true;
        sync(&mut t, true, SyncAlign::Caret);
        assert_eq!(t.preview_scroll.force, Some(2700.0));

        let mut t = tab();
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        t.editor_scroll.anchor = Some(200.0);
        t.editor_scroll.anchor_moved = true;
        sync(&mut t, true, SyncAlign::Top);
        assert!(t.preview_scroll.force.is_none());
        assert!(!t.editor_scroll.anchor_moved);
    }

    #[test]
    fn caret_align_resyncs_without_feedback_or_coast_back() {
        let mut t = tab();
        t.editor_scroll.offset = 400.0;
        t.editor_scroll.shown = 400.0;
        t.editor_scroll.anchor = Some(200.0);
        t.editor_scroll.anchor_moved = true;
        sync(&mut t, true, SyncAlign::Caret);
        assert!((t.preview_scroll.force.unwrap() - 600.0).abs() < 0.01);
        t.preview_scroll.offset = t.preview_scroll.force.take().unwrap();
        t.preview_scroll.shown = t.preview_scroll.offset;

        sync(&mut t, true, SyncAlign::Caret);
        assert!(t.editor_scroll.force.is_none());
        assert!(t.preview_scroll.force.is_none());

        t.preview_scroll.offset = 900.0;
        t.preview_scroll.shown = 900.0;
        t.preview_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Caret);
        assert!((t.editor_scroll.force.unwrap() - 600.0).abs() < 0.01);
        assert!(t.preview_scroll.force.is_none());
        t.editor_scroll.offset = t.editor_scroll.force.take().unwrap();
        t.editor_scroll.shown = t.editor_scroll.offset;

        sync(&mut t, true, SyncAlign::Caret);
        assert!(t.editor_scroll.force.is_none());
        assert!(t.preview_scroll.force.is_none());

        t.editor_scroll.anchor = Some(100.0);
        t.editor_scroll.anchor_moved = true;
        sync(&mut t, true, SyncAlign::Caret);
        assert!(t.editor_scroll.follow.is_none());
        assert!((t.preview_scroll.force.unwrap() - 900.0).abs() < 0.01);
    }

    #[test]
    fn bottom_align_puts_the_line_at_one_pane_bottom_at_the_other_pane_bottom() {
        let mut t = tab();
        t.preview_scroll.viewport_h = 300.0;
        t.editor_scroll.offset = 200.0;
        t.editor_scroll.shown = 200.0;
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Bottom);
        assert_eq!(
            t.preview_scroll.follow,
            Some(Follow::Anchor {
                line: 30.0,
                frac: 1.0
            })
        );
        let force = t.preview_scroll.force.take().expect("preview force");
        assert!(
            (force - 600.0).abs() < 0.01,
            "line 30 at y=900 - 300 = 600, got {force}"
        );

        t.preview_scroll.offset = 900.0;
        t.preview_scroll.shown = 900.0;
        t.preview_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Bottom);
        let force = t.editor_scroll.force.expect("editor force");
        assert!(
            (force - 400.0).abs() < 0.01,
            "line 40 at y=800 - 400 = 400, got {force}"
        );

        let mut t = tab();
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Bottom);
        assert_eq!(t.preview_scroll.follow, Some(Follow::Top));
        let mut t = tab();
        t.editor_scroll.offset = 1600.0;
        t.editor_scroll.shown = 1600.0;
        t.editor_scroll.user_scrolled = true;
        sync(&mut t, true, SyncAlign::Bottom);
        assert_eq!(t.preview_scroll.follow, Some(Follow::Bottom));
    }

    fn at(line: f32, last: f32, from: f32, to: f32) -> PageLine {
        let spot = |y: f32| ((y / 1000.0) as usize, y % 1000.0);
        PageLine {
            line,
            last,
            from: spot(from),
            to: spot(to),
            flow: true,
        }
    }

    fn flat((page, y): PageSpot) -> Option<f32> {
        Some(page as f32 * 1000.0 + y)
    }

    #[test]
    fn page_lines_give_setup_code_includes_and_long_lines_their_own_height() {
        let mut float = at(9.0, 9.0, 5.0, 25.0);
        float.flow = false;
        let l = PageLines::new(
            vec![
                at(6.0, 6.0, 100.0, 120.0),
                at(8.0, 8.0, 140.0, 5900.0),
                float,
                at(12.0, 12.0, 6000.0, 6300.0),
            ],
            20,
            1,
            0,
        );
        let m = l.map(0.0, 7000.0, flat);
        assert_eq!(m.y_for_line(0.0), 0.0);
        assert_eq!(m.y_for_line(3.0), 50.0, "setup code spreads over the top");
        assert_eq!(m.y_for_line(7.0), 120.0, "a blank line starts at the end");
        assert_eq!(m.y_for_line(8.5), 3020.0, "half way through the include");
        assert_eq!(m.y_for_line(12.5), 6150.0, "half way down a long line");
        assert_eq!(m.y_for_line(20.0), 7000.0);
        let mut last = -1.0;
        for i in 0..=200 {
            let y = m.y_for_line(i as f32 / 10.0);
            assert!(y >= last);
            last = y;
        }
        assert_eq!(l.place(9.5, &m, flat), 15.0, "a float has its own place");
        assert_eq!(l.place(7.0, &m, flat), 120.0);
        let gone = l.map(0.0, 7000.0, |s| flat(s).filter(|_| s.0 < 3));
        assert_eq!(gone.y_for_line(20.0), 7000.0, "pages that do not exist");
    }

    #[test]
    fn a_blank_line_before_a_page_break_stays_with_the_text_above() {
        let lines = vec![
            at(0.0, 0.0, 800.0, 820.0),
            at(4.0, 4.0, 1010.0, 1030.0),
            at(8.0, 8.0, 1050.0, 1070.0),
        ];
        let l = PageLines::new(lines, 9, 1, 0);
        let m = l.map(0.0, 2000.0, flat);
        assert_eq!(l.place(2.0, &m, flat), 820.0, "the next text is a page on");
        assert_eq!(
            l.place(6.0, &m, flat),
            m.y_for_line(6.0),
            "same page: in between"
        );
    }

    #[test]
    fn page_lines_follow_edits_until_the_next_compile() {
        let text: String = (0..20).map(|i| format!("line {i}\n")).collect();
        let mut doc = Doc::scratch(&text);
        let rows = (0..20).map(|i| i as f32);
        let rows = rows.map(|i| at(i, i, i * 100.0, i * 100.0 + 80.0));
        let mut l = PageLines::new(rows.collect(), 21, doc.version, 0);
        let mut pane = PaneScroll {
            follow: Some(Follow::Line(10.25)),
            ..Default::default()
        };
        let y = |l: &PageLines, line: f32| l.map(0.0, 2000.0, flat).y_for_line(line);
        doc.apply_edit(3..3, "xyz");
        l.follow_edits(&doc, &mut pane);
        assert_eq!(l.revision(), 0, "typing in a line changes nothing");
        let five = doc.text.find("line 5").expect("line 5");
        doc.apply_edit(five..five, "new\nnew\n");
        l.follow_edits(&doc, &mut pane);
        assert_eq!(l.revision(), 1);
        assert_eq!(
            (y(&l, 4.0), y(&l, 7.0), y(&l, 12.0)),
            (400.0, 500.0, 1000.0)
        );
        assert_eq!(pane.follow, Some(Follow::Line(12.25)));
        let end = doc.text.find("line 8").expect("line 8") + 6;
        doc.apply_edit(end..end + 1, "");
        l.follow_edits(&doc, &mut pane);
        assert_eq!((y(&l, 10.0), y(&l, 11.0)), (800.0, 1000.0));
        for _ in 0..200 {
            doc.apply_edit(0..0, "\n");
            l.follow_edits(&doc, &mut pane);
        }
        assert_eq!(y(&l, 211.0), 1000.0, "longer than the change log");
    }

    fn paged(rows: Vec<PageLine>, count: usize, total: f32) -> Tab {
        let mut t = Tab::new(1, "a.typ".into());
        t.editor_scroll = pane(
            count as f32 * 20.0,
            400.0,
            (0..count).map(|l| (l as f32, l as f32 * 20.0)).collect(),
        );
        t.preview_scroll = PaneScroll {
            content_h: total,
            viewport_h: 600.0,
            map: PageLines::new(rows, count, 0, 0).map(0.0, total, flat),
            paged: true,
            ..Default::default()
        };
        t
    }

    fn drag(t: &mut Tab, editor: bool, to: f32, align: SyncAlign) -> f32 {
        let (a, b) = if editor {
            (&mut t.editor_scroll, &mut t.preview_scroll)
        } else {
            (&mut t.preview_scroll, &mut t.editor_scroll)
        };
        (a.offset, a.shown, a.user_scrolled) = (to, to, true);
        b.force = None;
        sync(t, true, align);
        let b = if editor {
            &mut t.preview_scroll
        } else {
            &mut t.editor_scroll
        };
        let y = b.force.take().expect("driven");
        (b.offset, b.shown) = (y, y);
        y
    }

    #[test]
    fn paged_panes_meet_both_ends_without_a_jump() {
        let rows = || {
            (5..100)
                .map(|l| {
                    at(
                        l as f32,
                        l as f32,
                        70.0 + l as f32 * 50.0,
                        110.0 + l as f32 * 50.0,
                    )
                })
                .collect::<Vec<_>>()
        };
        for align in [SyncAlign::Top, SyncAlign::Bottom] {
            for editor in [true, false] {
                let mut t = paged(rows(), 100, 9000.0);
                let max = if editor { 1600.0 } else { 8400.0 };
                let (mut last, mut worst) = (0.0f32, 0.0f32);
                for i in 0..=1600 {
                    let y = drag(&mut t, editor, max * i as f32 / 1600.0, align);
                    assert!(y >= last - 0.01, "{align:?} {editor}: {last} -> {y}");
                    worst = worst.max(y - last);
                    last = y;
                }
                let end = if editor { 8400.0 } else { 1600.0 };
                assert_eq!(last, end, "{align:?} {editor}: both at the end");
                assert!(worst < 30.0, "{align:?} {editor}: step {worst}");
            }
        }
        let mut t = paged(rows(), 100, 9000.0);
        let y = drag(&mut t, true, 800.0, SyncAlign::Top);
        assert!((y - 2070.0).abs() < 0.01, "line 40 on top of both: {y}");
        let y = drag(&mut t, false, 2070.0, SyncAlign::Top);
        assert!((y - 800.0).abs() < 0.01, "and back: {y}");
    }

    #[test]
    fn a_revealed_caret_place_melts_away_while_scrolling() {
        let rows = || {
            (0..100)
                .map(|l| at(l as f32, l as f32, l as f32 * 90.0, l as f32 * 90.0 + 40.0))
                .collect::<Vec<_>>()
        };
        for (editor, down) in [(true, true), (true, false), (false, true), (false, false)] {
            let mut t = paged(rows(), 100, 9000.0);
            let before = drag(&mut t, true, 800.0, SyncAlign::Top);
            assert_eq!(before, 3600.0);
            let p = &mut t.preview_scroll;
            assert!(!p.reveal(3700.0, 0.5), "in view: nothing moves");
            assert!(p.reveal(4900.0, 0.5));
            let y = p.force.take().expect("forced");
            assert_eq!(y, 4600.0);
            (p.offset, p.shown) = (y, y);
            sync(&mut t, true, SyncAlign::Top);
            assert_eq!(t.preview_scroll.force, None, "it stays");
            assert_eq!(t.editor_scroll.force, None, "and moves nobody");
            let (from, mut last) = if editor { (800.0, y) } else { (y, 800.0) };
            let max = if editor { 1600.0 } else { 8400.0 };
            let end = if down { max } else { 0.0 };
            for i in 1..=800 {
                let to = from + (end - from) * i as f32 / 800.0;
                let y = drag(&mut t, editor, to, SyncAlign::Top);
                let step = if down { y - last } else { last - y };
                assert!(
                    (-0.01..30.0).contains(&step),
                    "{editor} {down}: {last} -> {y}"
                );
                last = y;
            }
            let ends = match (editor, down) {
                (true, true) => 8400.0,
                (false, true) => 1600.0,
                _ => 0.0,
            };
            assert_eq!(last, ends, "{editor} {down}");
            assert!(t.preview_scroll.lead.abs() < 0.01);
        }
    }

    #[test]
    fn an_editor_that_snaps_to_its_end_takes_the_preview_along() {
        let rows = (0..100).map(|l| l as f32);
        let rows = rows.map(|l| at(l, l, l * 90.0, l * 90.0 + 40.0)).collect();
        let mut t = paged(rows, 100, 9000.0);
        assert!(drag(&mut t, true, 1570.0, SyncAlign::Top) < 8390.0);
        let e = &mut t.editor_scroll;
        (e.offset, e.shown) = (1600.0, 1600.0);
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(t.preview_scroll.force.take(), Some(8400.0));
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(t.preview_scroll.force, None, "once");
    }

    #[test]
    fn a_last_step_of_less_than_a_pixel_still_brings_both_panes_to_the_end() {
        let rows = (0..100).map(|l| l as f32);
        let rows: Vec<_> = rows.map(|l| at(l, l, l * 90.0, l * 90.0 + 40.0)).collect();
        for editor in [true, false] {
            for down in [true, false] {
                let (max, far) = if editor {
                    (1600.0, 8400.0)
                } else {
                    (8400.0, 1600.0)
                };
                let (near, stop, end) = if down {
                    (max - 0.8, max - 0.3, far)
                } else {
                    (0.8, 0.3, 0.0)
                };
                let mut t = paged(rows.clone(), 100, 9000.0);
                drag(&mut t, editor, near, SyncAlign::Top);
                let p = &mut t.preview_scroll;
                (p.lead, p.lead_at) = (300.0, p.shown - 300.0);
                let y = drag(&mut t, editor, stop, SyncAlign::Top);
                assert_eq!(y, end, "{editor} {down}");
                assert_eq!(t.preview_scroll.lead, 0.0, "{editor} {down}");
            }
        }
    }

    #[test]
    fn a_held_preview_stays_while_the_editor_goes_to_a_clicked_line() {
        let rows = (0..100).map(|l| l as f32);
        let rows = rows.map(|l| at(l, l, l * 90.0, l * 90.0 + 40.0)).collect();
        let mut t = paged(rows, 100, 9000.0);
        let p = &mut t.preview_scroll;
        (p.offset, p.shown, p.hold) = (3000.0, 3000.0, true);
        let e = &mut t.editor_scroll;
        (e.offset, e.shown, e.user_scrolled) = (500.0, 500.0, true);
        sync(&mut t, true, SyncAlign::Top);
        assert_eq!(t.preview_scroll.force, None);
        t.preview_scroll.hold = false;
        let y = drag(&mut t, true, 510.0, SyncAlign::Top);
        assert!((3000.0..3050.0).contains(&y), "goes on from there: {y}");
    }

    #[test]
    fn a_new_layout_keeps_the_followed_line_and_the_revealed_place() {
        let rows = |step: f32| {
            (0..100)
                .map(|l| at(l as f32, l as f32, l as f32 * step, l as f32 * step + 20.0))
                .collect::<Vec<_>>()
        };
        let mut t = paged(rows(50.0), 100, 9000.0);
        drag(&mut t, true, 800.0, SyncAlign::Top);
        let p = &mut t.preview_scroll;
        assert!(p.reveal(p.offset + 900.0, 0.5));
        assert_eq!(p.force.take(), Some(2600.0));
        p.map = PageLines::new(rows(60.0), 100, 0, 0).map(0.0, 9000.0, flat);
        assert_eq!(p.refollow(8400.0), Some(3000.0), "line 40 and 600 more");
    }

    fn chapter(rows: usize, from: f32, step: f32, total: f32) -> Tab {
        let mut t = paged(Vec::new(), rows, total);
        let lines = (0..rows).map(|l| {
            let y = from + l as f32 * step;
            at(l as f32, l as f32, y, y + step)
        });
        let lines = PageLines::new(Vec::new(), rows, 0, 0).part(vec![lines.collect()], 0);
        lines.fit(&mut t.preview_scroll, total, flat);
        t
    }

    #[test]
    fn a_chapter_has_its_own_ends_in_the_book() {
        for (from, step, total) in [(9000.0, 50.0, 30000.0), (0.0, 30.0, 9000.0)] {
            for align in [SyncAlign::Top, SyncAlign::Bottom] {
                let mut t = chapter(100, from, step, total);
                let (top, end) = (from, from + 100.0 * step - 600.0);
                for editor in [true, false] {
                    let (a, b) = if editor {
                        ((0.0, 1600.0), (top, end))
                    } else {
                        ((top, end), (0.0, 1600.0))
                    };
                    for down in [true, false] {
                        let mut last = if down { b.0 } else { b.1 };
                        for i in 0..=1600 {
                            let part = i as f32 / 1600.0;
                            let part = if down { part } else { 1.0 - part };
                            let y = drag(&mut t, editor, a.0 + (a.1 - a.0) * part, align);
                            let step = if down { y - last } else { last - y };
                            assert!((-0.01..30.0).contains(&step), "{editor}: {last} -> {y}");
                            assert!((b.0..=b.1).contains(&y), "{editor}: {y} leaves {b:?}");
                            last = y;
                        }
                        assert_eq!(last, if down { b.1 } else { b.0 }, "{align:?} {editor}");
                    }
                }
                let far = drag(&mut t, false, total - 600.0, align);
                assert_eq!(far, 1600.0, "the book goes on below the chapter");
            }
        }
    }

    #[test]
    fn a_chapter_shorter_than_the_screen_stands_still() {
        for align in [SyncAlign::Top, SyncAlign::Bottom] {
            let mut t = chapter(100, 5000.0, 4.0, 9000.0);
            for to in [0.0, 1.0, 700.0, 1599.0, 1600.0] {
                assert_eq!(drag(&mut t, true, to, align), 5000.0, "{align:?} {to}");
            }
            let mut last = 0.0f32;
            for i in 0..=500 {
                let y = drag(&mut t, false, 4950.0 + i as f32, align);
                assert!(
                    (-0.01..60.0).contains(&(y - last)),
                    "{align:?}: {last} -> {y}"
                );
                last = y;
            }
            assert_eq!(last, 1600.0, "{align:?}: it has left the screen");
            let mut t = chapter(100, 8600.0, 4.0, 9000.0);
            assert_eq!(drag(&mut t, true, 900.0, align), 8400.0, "at the very end");
            assert_eq!(drag(&mut t, false, 8400.0, align), 0.0);
        }
    }

    #[test]
    fn a_chapter_just_shorter_than_the_screen_moves_the_editor_in_one_step() {
        let mut t = chapter(100, 5000.0, 4.0, 9000.0);
        assert_eq!(drag(&mut t, true, 1600.0, SyncAlign::Top), 5000.0);
        let back = drag(&mut t, false, 5050.0, SyncAlign::Top);
        assert!(back < 400.0, "a known limit: from 1600 to {back}");
        let mut t = chapter(100, 5000.0, 6.01, 9000.0);
        let far = drag(&mut t, false, 5050.0, SyncAlign::Top);
        assert_eq!(far, 1600.0, "a known limit: one notch, the whole editor");
    }

    #[test]
    fn a_file_that_shows_nothing_moves_no_preview() {
        for align in [SyncAlign::Top, SyncAlign::Bottom, SyncAlign::Caret] {
            let mut t = chapter(0, 0.0, 1.0, 9000.0);
            t.editor_scroll.user_scrolled = true;
            sync(&mut t, true, align);
            assert_eq!(t.preview_scroll.force, None, "{align:?}");
            let p = &mut t.preview_scroll;
            assert!(!p.shows_part());
            p.offset = 100.0;
            for follow in [Follow::Top, Follow::Bottom, Follow::Line(50.0)] {
                p.follow = Some(follow);
                assert_eq!(p.refollow(8400.0), None, "{follow:?}");
            }
            assert!(!p.reveal(4000.0, 0.5));
            assert_eq!(p.force, None);
        }
    }

    #[test]
    fn a_file_included_twice_stays_with_the_copy_on_the_screen() {
        let copy = |y: f32| {
            vec![
                at(0.0, 0.0, y, y + 100.0),
                at(5.0, 5.0, y + 300.0, y + 400.0),
            ]
        };
        let all = vec![copy(1000.0), copy(5000.0)];
        let mut l = PageLines::new(Vec::new(), 10, 0, 0).part(all, 0);
        let mut now = |from: f32| {
            l.choose(from..from + 600.0, flat);
            (l.copy(), l.revision())
        };
        assert_eq!(now(0.0), (0, 0), "none in view: the first");
        assert_eq!(now(5300.0), (1, 1));
        assert_eq!(now(3000.0), (1, 1));
        assert_eq!(now(900.0), (0, 2));
    }

    #[test]
    fn a_settled_editor_at_its_end_drives_nobody_with_any_align() {
        for align in [SyncAlign::Top, SyncAlign::Bottom, SyncAlign::Caret] {
            let rows = (0..100).map(|l| l as f32);
            let rows = rows.map(|l| at(l, l, l * 90.0, l * 90.0 + 40.0)).collect();
            let mut t = paged(rows, 100, 9000.0);
            t.editor_scroll.anchor = Some(200.0);
            drag(&mut t, true, 1600.0, align);
            for _ in 0..3 {
                sync(&mut t, true, align);
                assert_eq!(t.preview_scroll.force, None, "{align:?}");
            }
        }
    }
}
