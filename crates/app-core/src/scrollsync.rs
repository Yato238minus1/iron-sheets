use crate::tabs::Tab;
use iron_sheets_core::config::SyncAlign;
pub use iron_sheets_core::scrollsync::ScrollMap;

#[derive(Debug, Clone, Default)]
pub struct PaneScroll {
    pub offset: f32,
    pub viewport_h: f32,
    pub content_h: f32,
    pub force: Option<f32>,
    pub user_scrolled: bool,
    pub touched: bool,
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
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Follow {
    Top,
    Bottom,
    Line(f32),
    Anchor { line: f32, frac: f32 },
    Fraction(f32),
}

impl PaneScroll {
    pub fn max_offset(&self) -> f32 {
        (self.content_h - self.viewport_h).max(0.0)
    }

    pub fn follow_offset(&self, follow: Follow, max_offset: f32) -> f32 {
        let y = match follow {
            Follow::Top => 0.0,
            Follow::Bottom => max_offset,
            Follow::Line(l) => self.map.y_for_line(l),
            Follow::Anchor { line, frac } => self.map.y_for_line(line) - frac * self.viewport_h,
            Follow::Fraction(f) => f * max_offset,
        };
        y.clamp(0.0, max_offset)
    }
}

const EDGE: f32 = 0.5;

fn drive_top(a: &PaneScroll, b: &PaneScroll) -> Follow {
    let max_a = a.max_offset();
    if a.shown <= EDGE {
        Follow::Top
    } else if max_a > 0.0 && a.shown >= max_a - EDGE {
        Follow::Bottom
    } else if a.map.is_empty() || b.map.is_empty() {
        Follow::Fraction(if max_a > 0.0 { a.shown / max_a } else { 0.0 })
    } else {
        Follow::Line(a.map.line_for_y(a.shown))
    }
}

fn drive(a: &PaneScroll, b: &mut PaneScroll, align: SyncAlign) {
    let (max_a, max_b) = (a.max_offset(), b.max_offset());
    let follow = match align {
        SyncAlign::Top => drive_top(a, b),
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
                        line: a.map.line_for_y(a.shown + anchor),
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
    let (e, p) = (&mut tab.editor_scroll, &mut tab.preview_scroll);
    let e_moved = e.user_scrolled || (caret && e.anchor_moved);
    let p_moved = p.user_scrolled || (caret && p.anchor_moved);
    if resync && !e_moved && !p_moved {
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
}
