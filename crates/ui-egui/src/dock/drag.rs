use egui::{Pos2, Rect, ViewportId, pos2};
use iron_sheets_app_core::layout::{Area, GroupId, Place, Side, TabId};

const SPLIT_EDGE: f32 = 0.2;
const AREA_EDGE: f32 = 10.0;
pub const SIDE_BAND: f32 = 12.0;

pub struct Drag {
    pub tabs: Vec<TabId>,
    pub title: String,
    pub from: ViewportId,
    pub last: Option<Pos2>,
}

pub struct GroupFrame {
    pub area: Area,
    pub group: GroupId,
    pub viewport: ViewportId,
    pub rect: Rect,
    pub bar: Option<Rect>,
    pub tabs: Vec<Rect>,
}

pub struct AreaFrame {
    pub area: Area,
    pub viewport: ViewportId,
    pub rect: Rect,
    pub groups: usize,
}

pub struct Zone {
    pub viewport: ViewportId,
    pub rect: Rect,
    pub place: Place,
    pub preview: Rect,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Preview {
    Fill(Rect),
    Insert { x: f32, bar: Rect },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Target {
    pub place: Place,
    pub viewport: ViewportId,
    pub preview: Preview,
    pub share: f32,
}

#[derive(Default)]
pub struct Frames {
    pub zones: Vec<Zone>,
    pub groups: Vec<GroupFrame>,
    pub areas: Vec<AreaFrame>,
}

impl Frames {
    pub fn retain(&mut self, keep: impl Fn(ViewportId) -> bool) {
        self.zones.retain(|z| keep(z.viewport));
        self.groups.retain(|g| keep(g.viewport));
        self.areas.retain(|a| keep(a.viewport));
    }
}

pub fn share(view: bool, area: Area) -> f32 {
    if view && !area.is_sidebar() { 0.3 } else { 0.5 }
}

fn part(r: Rect, side: Side, share: f32) -> Rect {
    match side {
        Side::Left => r.with_max_x(r.left() + r.width() * share),
        Side::Right => r.with_min_x(r.right() - r.width() * share),
        Side::Top => r.with_max_y(r.top() + r.height() * share),
        Side::Bottom => r.with_min_y(r.bottom() - r.height() * share),
    }
}

fn nearest_side(r: Rect, p: Pos2) -> (Side, f32) {
    [
        (Side::Left, (p.x - r.left()) / r.width()),
        (Side::Right, (r.right() - p.x) / r.width()),
        (Side::Top, (p.y - r.top()) / r.height()),
        (Side::Bottom, (r.bottom() - p.y) / r.height()),
    ]
    .into_iter()
    .min_by(|a, b| a.1.total_cmp(&b.1))
    .unwrap_or((Side::Right, 1.0))
}

pub fn insert_x(tabs: &[Rect], bar: Rect, index: usize) -> f32 {
    tabs.get(index)
        .map(|r| r.left() - 1.0)
        .or_else(|| tabs.last().map(|r| r.right() + 1.0))
        .unwrap_or(bar.left() + super::look::BAR_INSET)
}

impl Frames {
    pub fn at(&self, viewport: ViewportId, p: Pos2, view: bool) -> Option<Target> {
        let target = |place, preview, share| {
            Some(Target {
                place,
                viewport,
                preview,
                share,
            })
        };
        if let Some(z) = self
            .zones
            .iter()
            .find(|z| z.viewport == viewport && z.rect.contains(p))
        {
            return target(z.place, Preview::Fill(z.preview), 0.5);
        }
        let group = self
            .groups
            .iter()
            .rev()
            .find(|g| g.viewport == viewport && g.rect.contains(p));
        let area = self.areas.iter().rev().find(|a| {
            a.viewport == viewport && a.rect.contains(p) && group.is_none_or(|g| g.area == a.area)
        });
        let Some(g) = group else {
            let a = area?;
            return target(Place::Area(a.area), Preview::Fill(a.rect), 0.5);
        };
        let share = share(view, g.area);
        if let Some(bar) = g.bar.filter(|b| b.contains(p)) {
            let index = crate::tab_ui::insert_slot(&g.tabs, p.x);
            return target(
                Place::Tab {
                    group: g.group,
                    index,
                },
                Preview::Insert {
                    x: insert_x(&g.tabs, bar, index),
                    bar,
                },
                share,
            );
        }
        if let Some(a) = area.filter(|a| a.groups > 1) {
            let r = a.rect;
            let side = [
                (Side::Left, p.x - r.left()),
                (Side::Right, r.right() - p.x),
                (Side::Bottom, r.bottom() - p.y),
            ]
            .into_iter()
            .find(|(_, d)| *d < AREA_EDGE);
            if let Some((side, _)) = side {
                return target(
                    Place::Edge { area: a.area, side },
                    Preview::Fill(part(r, side, share)),
                    share,
                );
            }
        }
        let body = g.bar.map_or(g.rect, |b| g.rect.with_min_y(b.bottom()));
        let (side, d) = nearest_side(body, p);
        if d < SPLIT_EDGE {
            target(
                Place::Split {
                    group: g.group,
                    side,
                },
                Preview::Fill(part(g.rect, side, share)),
                share,
            )
        } else {
            target(
                Place::Tab {
                    group: g.group,
                    index: usize::MAX,
                },
                Preview::Fill(g.rect),
                share,
            )
        }
    }
}

pub fn to_local(p: Pos2, (from, scale): (Rect, f32), (to, to_scale): (Rect, f32)) -> Option<Pos2> {
    let screen = (from.min + p.to_vec2()) * (scale / to_scale);
    to.contains(screen)
        .then(|| pos2(screen.x - to.min.x, screen.y - to.min.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;
    use iron_sheets_app_core::layout::Layout;

    fn frames(groups: usize) -> (Frames, GroupId) {
        let mut l = Layout::default();
        l.move_tabs(&[1], Place::Area(Area::Main), 0.5);
        let group = l.find(1).expect("group").1.id;
        let rect = Rect::from_min_size(pos2(100.0, 0.0), vec2(400.0, 324.0));
        let bar = rect.with_max_y(24.0);
        let tab = |x: f32| Rect::from_min_size(pos2(x, 0.0), vec2(80.0, 24.0));
        let f = Frames {
            zones: Vec::new(),
            groups: vec![GroupFrame {
                area: Area::Main,
                group,
                viewport: ViewportId::ROOT,
                rect,
                bar: Some(bar),
                tabs: vec![tab(140.0), tab(220.0)],
            }],
            areas: vec![
                AreaFrame {
                    area: Area::Main,
                    viewport: ViewportId::ROOT,
                    rect,
                    groups,
                },
                AreaFrame {
                    area: Area::Left,
                    viewport: ViewportId::ROOT,
                    rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 324.0)),
                    groups: 0,
                },
            ],
        };
        (f, group)
    }

    fn place(f: &Frames, x: f32, y: f32) -> Option<Place> {
        f.at(ViewportId::ROOT, pos2(x, y), true).map(|t| t.place)
    }

    #[test]
    fn edges_split_the_middle_joins_and_the_bar_inserts() {
        let (f, group) = frames(1);
        let split = |side| Some(Place::Split { group, side });
        let tab = |index| Some(Place::Tab { group, index });
        assert_eq!(place(&f, 110.0, 170.0), split(Side::Left));
        assert_eq!(place(&f, 490.0, 170.0), split(Side::Right));
        assert_eq!(place(&f, 300.0, 40.0), split(Side::Top));
        assert_eq!(place(&f, 300.0, 315.0), split(Side::Bottom));
        assert_eq!(place(&f, 300.0, 170.0), tab(usize::MAX));
        assert_eq!(place(&f, 150.0, 12.0), tab(0));
        assert_eq!(place(&f, 230.0, 12.0), tab(1));
        assert_eq!(place(&f, 450.0, 12.0), tab(2));
        assert_eq!(place(&f, 50.0, 170.0), Some(Place::Area(Area::Left)));
        assert_eq!(place(&f, 700.0, 170.0), None);
        let other = ViewportId::from_hash_of("other");
        assert_eq!(f.at(other, pos2(300.0, 170.0), true), None);
    }

    #[test]
    fn the_outer_band_of_a_split_area_splits_the_whole_area() {
        let (f, group) = frames(2);
        let edge = |side| {
            Some(Place::Edge {
                area: Area::Main,
                side,
            })
        };
        assert_eq!(place(&f, 495.0, 170.0), edge(Side::Right));
        assert_eq!(place(&f, 300.0, 320.0), edge(Side::Bottom));
        assert_eq!(
            place(&f, 470.0, 170.0),
            Some(Place::Split {
                group,
                side: Side::Right
            })
        );
    }

    #[test]
    fn the_preview_shows_the_share_the_drop_gives() {
        let (f, _) = frames(1);
        let t = f.at(ViewportId::ROOT, pos2(490.0, 170.0), true).expect("t");
        let Preview::Fill(r) = t.preview else {
            panic!("fill")
        };
        assert!((r.width() - 120.0).abs() < 0.01 && r.right() == 500.0);
        let t = f.at(ViewportId::ROOT, pos2(450.0, 12.0), true).expect("t");
        assert!(matches!(t.preview, Preview::Insert { x, .. } if x == 301.0));
    }

    #[test]
    fn a_pointer_outside_its_window_is_found_in_the_window_under_it() {
        let a = Rect::from_min_size(pos2(100.0, 100.0), vec2(400.0, 300.0));
        let b = Rect::from_min_size(pos2(600.0, 50.0), vec2(400.0, 300.0));
        let (a, b) = ((a, 1.0), (b, 1.0));
        assert_eq!(to_local(pos2(550.0, 10.0), a, b), Some(pos2(50.0, 60.0)));
        assert_eq!(to_local(pos2(10.0, 10.0), a, b), None);
        let large = (
            Rect::from_min_size(pos2(0.0, 0.0), vec2(1700.0, 900.0)),
            1.5,
        );
        let beside = (
            Rect::from_min_size(pos2(2560.0, 0.0), vec2(800.0, 600.0)),
            1.0,
        );
        let p = to_local(pos2(2000.0, 100.0), large, beside);
        assert_eq!(p, Some(pos2(440.0, 150.0)), "150 % beside 100 %");
    }
}
