use crate::state::SidebarView;
use crate::tabs::Tabs;
use iron_sheets_core::workspace::DockNode;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

pub type TabId = u64;

pub fn is_view(id: TabId) -> bool {
    id >= SidebarView::TAB_BASE
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Area {
    Main,
    Window(u32),
    Left,
    Right,
}

impl Area {
    pub fn is_window(self) -> bool {
        matches!(self, Area::Window(_))
    }

    pub fn is_sidebar(self) -> bool {
        matches!(self, Area::Left | Area::Right)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct GroupId(u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SplitId(u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    fn vertical(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }

    fn first(self) -> bool {
        matches!(self, Side::Left | Side::Top)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Tab { group: GroupId, index: usize },
    Split { group: GroupId, side: Side },
    Edge { area: Area, side: Side },
    Area(Area),
    NewWindow,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockOp {
    Split(Side),
    To(Area),
    NewWindow,
    MoveStep { forward: bool },
    Shift { forward: bool },
    FocusStep { forward: bool },
    ToggleRight,
    Reset,
    AnotherTree,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Group {
    pub id: GroupId,
    tabs: Vec<TabId>,
    active: usize,
}

impl Group {
    pub fn tabs(&self) -> &[TabId] {
        &self.tabs
    }

    pub fn shown(&self) -> Option<TabId> {
        self.tabs.get(self.active).copied()
    }

    fn show(&mut self, tab: TabId) {
        if let Some(i) = self.tabs.iter().position(|t| *t == tab) {
            self.active = i;
        }
    }

    fn insert(&mut self, at: usize, tabs: &[TabId]) {
        let shown = self.shown();
        let at = at.min(self.tabs.len());
        self.tabs.splice(at..at, tabs.iter().copied());
        if let Some(s) = shown {
            self.show(s);
        }
    }

    fn remove(&mut self, tab: TabId) {
        if let Some(i) = self.tabs.iter().position(|t| *t == tab) {
            self.tabs.remove(i);
            if i < self.active {
                self.active -= 1;
            }
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Group(Group),
    Split {
        id: SplitId,
        vertical: bool,
        fraction: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

impl Node {
    fn visit<'a>(&'a self, f: &mut impl FnMut(&'a Group)) {
        match self {
            Node::Group(g) => f(g),
            Node::Split { a, b, .. } => {
                a.visit(f);
                b.visit(f);
            }
        }
    }

    fn find(&self, hit: &impl Fn(&Group) -> bool) -> Option<&Group> {
        match self {
            Node::Group(g) => hit(g).then_some(g),
            Node::Split { a, b, .. } => a.find(hit).or_else(|| b.find(hit)),
        }
    }

    fn group_mut(&mut self, id: GroupId) -> Option<&mut Group> {
        match self {
            Node::Group(g) => (g.id == id).then_some(g),
            Node::Split { a, b, .. } => a.group_mut(id).or_else(|| b.group_mut(id)),
        }
    }

    fn without_empty(self) -> Option<Node> {
        match self {
            Node::Group(g) => (!g.tabs.is_empty()).then_some(Node::Group(g)),
            Node::Split {
                id,
                vertical,
                fraction,
                a,
                b,
            } => match (a.without_empty(), b.without_empty()) {
                (Some(a), Some(b)) => Some(Node::Split {
                    id,
                    vertical,
                    fraction,
                    a: Box::new(a),
                    b: Box::new(b),
                }),
                (one, None) | (None, one) => one,
            },
        }
    }

    fn split_at(self, at: GroupId, id: SplitId, side: Side, share: f32, new: Group) -> Node {
        match self {
            Node::Group(g) if g.id == at => Node::Group(g).beside(id, side, share, new),
            Node::Group(g) => Node::Group(g),
            Node::Split {
                id: own,
                vertical,
                fraction,
                a,
                b,
            } => {
                let mut in_a = false;
                a.visit(&mut |g| in_a |= g.id == at);
                let (a, b) = if in_a {
                    (Box::new(a.split_at(at, id, side, share, new)), b)
                } else {
                    (a, Box::new(b.split_at(at, id, side, share, new)))
                };
                Node::Split {
                    id: own,
                    vertical,
                    fraction,
                    a,
                    b,
                }
            }
        }
    }

    fn beside(self, id: SplitId, side: Side, share: f32, new: Group) -> Node {
        let (old, new) = (Box::new(self), Box::new(Node::Group(new)));
        let (fraction, a, b) = if side.first() {
            (share, new, old)
        } else {
            (1.0 - share, old, new)
        };
        Node::Split {
            id,
            vertical: side.vertical(),
            fraction,
            a,
            b,
        }
    }

    fn set_fraction(&mut self, split: SplitId, value: f32) -> bool {
        match self {
            Node::Group(_) => false,
            Node::Split {
                id, fraction, a, b, ..
            } => {
                if *id == split {
                    *fraction = value;
                    return true;
                }
                a.set_fraction(split, value) || b.set_fraction(split, value)
            }
        }
    }

    fn export(&self) -> DockNode {
        match self {
            Node::Group(g) => DockNode::Leaf {
                tabs: g.tabs.clone(),
                active: g.active,
            },
            Node::Split {
                vertical,
                fraction,
                a,
                b,
                ..
            } => DockNode::Split {
                vertical: *vertical,
                fraction: *fraction,
                a: Box::new(a.export()),
                b: Box::new(b.export()),
            },
        }
    }
}

#[derive(Default, Debug)]
pub struct Layout {
    areas: BTreeMap<Area, Node>,
    recent: FxHashMap<Area, GroupId>,
    focus: Option<GroupId>,
    next: u32,
    revision: u64,
}

impl Layout {
    fn fresh(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    fn new_group(&mut self, tabs: Vec<TabId>) -> Group {
        Group {
            id: GroupId(self.fresh()),
            tabs,
            active: 0,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn root(&self, area: Area) -> Option<&Node> {
        self.areas.get(&area)
    }

    pub fn groups(&self) -> Vec<(Area, &Group)> {
        let mut out = Vec::new();
        for (area, n) in &self.areas {
            n.visit(&mut |g| out.push((*area, g)));
        }
        out
    }

    pub fn groups_in(&self, area: Area) -> Vec<&Group> {
        let mut out = Vec::new();
        if let Some(n) = self.root(area) {
            n.visit(&mut |g| out.push(g));
        }
        out
    }

    pub fn tabs_in(&self, area: Area) -> Vec<TabId> {
        self.groups_in(area)
            .iter()
            .flat_map(|g| g.tabs.iter().copied())
            .collect()
    }

    pub fn windows(&self) -> impl Iterator<Item = u32> + '_ {
        self.areas.keys().filter_map(|a| match a {
            Area::Window(w) => Some(*w),
            _ => None,
        })
    }

    fn find_by(&self, hit: &impl Fn(&Group) -> bool) -> Option<(Area, &Group)> {
        self.areas
            .iter()
            .find_map(|(area, n)| Some((*area, n.find(hit)?)))
    }

    pub fn group(&self, id: GroupId) -> Option<(Area, &Group)> {
        self.find_by(&|g| g.id == id)
    }

    pub fn find(&self, tab: TabId) -> Option<(Area, &Group)> {
        self.find_by(&|g| g.tabs.contains(&tab))
    }

    pub fn area_of(&self, tab: TabId) -> Option<Area> {
        self.find(tab).map(|(a, _)| a)
    }

    pub fn contains(&self, tab: TabId) -> bool {
        self.find(tab).is_some()
    }

    pub fn is_shown(&self, tab: TabId) -> bool {
        self.find(tab).is_some_and(|(_, g)| g.shown() == Some(tab))
    }

    pub fn note_order(&self) -> Vec<TabId> {
        self.groups()
            .iter()
            .flat_map(|(_, g)| g.tabs.iter().copied())
            .filter(|t| !is_view(*t))
            .collect()
    }

    pub fn focused(&self) -> Option<(Area, &Group)> {
        self.focus.and_then(|g| self.group(g))
    }

    pub fn focused_tab(&self) -> Option<TabId> {
        self.focused().and_then(|(_, g)| g.shown())
    }

    pub fn focus(&mut self, group: GroupId) {
        if let Some(area) = self.group(group).map(|(a, _)| a) {
            self.recent.insert(area, group);
            self.focus = Some(group);
        }
    }

    pub fn current(&self, area: Area) -> Option<GroupId> {
        let groups = self.groups_in(area);
        self.recent
            .get(&area)
            .copied()
            .filter(|r| groups.iter().any(|g| g.id == *r))
            .or_else(|| groups.first().map(|g| g.id))
    }

    pub fn step(&self, from: GroupId, forward: bool) -> Option<GroupId> {
        let ids: Vec<GroupId> = self.groups().iter().map(|(_, g)| g.id).collect();
        let i = ids.iter().position(|g| *g == from)?;
        let n = ids.len();
        Some(ids[if forward { i + 1 } else { i + n - 1 } % n])
    }

    fn group_mut(&mut self, id: GroupId) -> Option<&mut Group> {
        self.areas.values_mut().find_map(|n| n.group_mut(id))
    }

    pub fn show(&mut self, tab: TabId) {
        let Some((id, shown)) = self.find(tab).map(|(_, g)| (g.id, g.shown())) else {
            return;
        };
        if shown != Some(tab) {
            self.revision += 1;
            if let Some(g) = self.group_mut(id) {
                g.show(tab);
            }
        }
        self.focus(id);
    }

    pub fn set_fraction(&mut self, split: SplitId, fraction: f32) {
        if self
            .areas
            .values_mut()
            .any(|n| n.set_fraction(split, fraction.clamp(0.0, 1.0)))
        {
            self.revision += 1;
        }
    }

    pub fn replace(&mut self, old: TabId, new: TabId) {
        let Some(id) = self.find(old).map(|(_, g)| g.id) else {
            return;
        };
        self.remove_where(|t| t == new);
        if let Some(t) = self
            .group_mut(id)
            .and_then(|g| g.tabs.iter_mut().find(|t| **t == old))
        {
            *t = new;
        }
        self.revision += 1;
    }

    pub fn remove(&mut self, tab: TabId) {
        self.remove_where(|t| t == tab);
    }

    pub fn remove_where(&mut self, gone: impl Fn(TabId) -> bool) {
        let hit: Vec<(GroupId, TabId)> = self
            .groups()
            .iter()
            .flat_map(|(_, g)| g.tabs.iter().map(|t| (g.id, *t)))
            .filter(|(_, t)| gone(*t))
            .collect();
        if hit.is_empty() {
            return;
        }
        for (g, t) in hit {
            if let Some(g) = self.group_mut(g) {
                g.remove(t);
            }
        }
        self.prune();
    }

    fn prune(&mut self) {
        self.areas = std::mem::take(&mut self.areas)
            .into_iter()
            .filter_map(|(a, n)| Some((a, n.without_empty()?)))
            .collect();
        self.revision += 1;
    }

    fn put(&mut self, tabs: &[TabId], place: Place, share: f32) -> Option<GroupId> {
        match place {
            Place::Tab { group, index } => {
                self.group_mut(group)?.insert(index, tabs);
                Some(group)
            }
            Place::Split { group, side } => {
                let area = self.group(group)?.0;
                let (id, new) = (SplitId(self.fresh()), self.new_group(tabs.to_vec()));
                let gid = new.id;
                let root = self.areas.remove(&area)?;
                self.areas
                    .insert(area, root.split_at(group, id, side, share, new));
                Some(gid)
            }
            Place::Edge { area, side } => {
                let (id, new) = (SplitId(self.fresh()), self.new_group(tabs.to_vec()));
                let gid = new.id;
                let root = match self.areas.remove(&area) {
                    Some(root) => root.beside(id, side, share, new),
                    None => Node::Group(new),
                };
                self.areas.insert(area, root);
                Some(gid)
            }
            Place::Area(area) => match self.current(area) {
                Some(group) => self.put(
                    tabs,
                    Place::Tab {
                        group,
                        index: usize::MAX,
                    },
                    share,
                ),
                None => {
                    let new = self.new_group(tabs.to_vec());
                    let gid = new.id;
                    self.areas.insert(area, Node::Group(new));
                    Some(gid)
                }
            },
            Place::NewWindow => {
                let area = Area::Window(self.fresh());
                self.put(tabs, Place::Area(area), share)
            }
        }
    }

    pub fn changes(&self, tabs: &[TabId], place: Place) -> bool {
        let emptied = |g: &Group| g.tabs.iter().all(|t| tabs.contains(t));
        match place {
            Place::Tab { group, index } => self.group(group).is_some_and(|(_, g)| {
                !emptied(g) && {
                    let mut after = g.tabs.clone();
                    let at = index.min(after.len());
                    let gone = after[..at].iter().filter(|t| tabs.contains(t)).count();
                    after.retain(|t| !tabs.contains(t));
                    after.splice(at - gone..at - gone, tabs.iter().copied());
                    after != g.tabs
                }
            }),
            Place::Split { group, .. } => self.group(group).is_some_and(|(_, g)| !emptied(g)),
            Place::Edge { area, .. } => {
                let groups = self.groups_in(area);
                !(groups.len() == 1 && emptied(groups[0]))
            }
            Place::Area(area) => {
                let there = self.tabs_in(area);
                !tabs.iter().all(|t| there.contains(t))
            }
            Place::NewWindow => !self
                .groups()
                .iter()
                .any(|(a, g)| a.is_window() && emptied(g) && self.groups_in(*a).len() == 1),
        }
    }

    pub fn move_tabs(&mut self, tabs: &[TabId], mut place: Place, share: f32) -> bool {
        let Some(&first) = tabs.first() else {
            return false;
        };
        let shown = self
            .find(first)
            .and_then(|(_, g)| g.shown())
            .filter(|t| tabs.contains(t))
            .unwrap_or(first);
        if !self.changes(tabs, place) {
            self.show(shown);
            return false;
        }
        if let Place::Tab { group, index } = &mut place {
            if let Some((_, g)) = self.group(*group) {
                let at = (*index).min(g.tabs.len());
                *index = at - g.tabs[..at].iter().filter(|t| tabs.contains(t)).count();
            }
        }
        self.remove_where(|t| tabs.contains(&t));
        self.revision += 1;
        if self.put(tabs, place, share).is_none() {
            self.put(tabs, Place::Area(Area::Main), share);
        }
        self.show(shown);
        true
    }

    pub fn place_beside(&mut self, tab: TabId, anchor: TabId, after: bool) {
        let Some((_, g)) = self.find(anchor).filter(|_| tab != anchor) else {
            return;
        };
        let at = g.tabs.iter().position(|t| *t == anchor).unwrap_or(0);
        let place = Place::Tab {
            group: g.id,
            index: at + usize::from(after),
        };
        self.move_tabs(&[tab], place, 0.5);
    }

    fn import_node(&mut self, n: &DockNode) -> Node {
        match n {
            DockNode::Leaf { tabs, active } => {
                let mut g = self.new_group(tabs.clone());
                g.active = (*active).min(tabs.len().saturating_sub(1));
                Node::Group(g)
            }
            DockNode::Split {
                vertical,
                fraction,
                a,
                b,
            } => Node::Split {
                id: SplitId(self.fresh()),
                vertical: *vertical,
                fraction: *fraction,
                a: Box::new(self.import_node(a)),
                b: Box::new(self.import_node(b)),
            },
        }
    }

    pub fn import(&mut self, area: Area, n: &DockNode) {
        let node = self.import_node(n);
        self.areas.insert(area, node);
        self.prune();
    }

    pub fn import_window(&mut self, n: &DockNode) -> u32 {
        let w = self.fresh();
        self.import(Area::Window(w), n);
        w
    }

    pub fn clear(&mut self) {
        self.areas.clear();
        self.recent.clear();
        self.focus = None;
        self.revision += 1;
    }

    pub fn export(&self, area: Area) -> Option<DockNode> {
        self.root(area).map(Node::export)
    }

    pub fn adopt_order(&self, tabs: &mut Tabs) {
        let order = self.note_order();
        if order.len() != tabs.tabs.len()
            || !order.iter().zip(&tabs.tabs).any(|(a, t)| *a != t.id)
            || !order.iter().all(|id| tabs.tabs.iter().any(|t| t.id == *id))
        {
            return;
        }
        for (to, id) in order.iter().enumerate() {
            if let Some(from) = tabs.tabs.iter().position(|t| t.id == *id) {
                tabs.move_tab(from, to);
            }
        }
    }

    pub fn follow(&mut self, tabs: &mut Tabs) {
        let ids: Vec<TabId> = tabs.tabs.iter().map(|t| t.id).collect();
        self.remove_where(|t| !is_view(t) && !ids.contains(&t));
        for (k, id) in ids.iter().enumerate() {
            if self.contains(*id) {
                continue;
            }
            let near = |j: Option<usize>, after: usize| {
                let anchor = *ids.get(j?)?;
                let (area, g) = self.find(anchor)?;
                (!area.is_sidebar()).then(|| Place::Tab {
                    group: g.id,
                    index: g.tabs.iter().position(|t| *t == anchor).unwrap_or(0) + after,
                })
            };
            let place = near(k.checked_sub(1), 1)
                .or_else(|| near(Some(k + 1), 0))
                .unwrap_or(Place::Area(Area::Main));
            self.put(&[*id], place, 0.5);
            self.revision += 1;
        }
        if self.root(Area::Main).is_none() && !tabs.tabs.is_empty() {
            let i = tabs.push_tab(
                std::path::PathBuf::new(),
                iron_sheets_core::config::ViewMode::Split,
                true,
            );
            self.put(&[tabs.tabs[i].id], Place::Area(Area::Main), 0.5);
            self.revision += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_core::config::ViewMode;
    use std::path::PathBuf;

    fn tabs(names: &[&str]) -> Tabs {
        let mut t = Tabs::default();
        for n in names {
            t.open(&PathBuf::from(n), true, false, ViewMode::Source);
        }
        t
    }

    fn with(names: &[&str]) -> (Layout, Tabs, Vec<TabId>) {
        let (mut l, mut t) = (Layout::default(), tabs(names));
        l.follow(&mut t);
        let ids = t.tabs.iter().map(|t| t.id).collect();
        (l, t, ids)
    }

    fn group_of(l: &Layout, tab: TabId) -> GroupId {
        l.find(tab).expect("docked").1.id
    }

    fn split(l: &mut Layout, tab: TabId, at: TabId, side: Side) {
        let group = group_of(l, at);
        l.move_tabs(&[tab], Place::Split { group, side }, 0.5);
    }

    #[test]
    fn every_tab_goes_to_every_area_and_back() {
        let view = SidebarView::Outline.tab_id();
        let (mut l, _, ids) = with(&["a", "b", "c"]);
        l.move_tabs(&[view], Place::Area(Area::Left), 0.3);
        for tab in [ids[0], view] {
            for area in [Area::Right, Area::Main, Area::Left] {
                l.move_tabs(&[tab], Place::Area(area), 0.5);
                assert_eq!(l.area_of(tab), Some(area));
                assert_eq!(l.focused_tab(), Some(tab));
            }
            assert!(l.move_tabs(&[tab], Place::NewWindow, 0.5));
            assert!(l.area_of(tab).is_some_and(Area::is_window));
            assert!(
                !l.move_tabs(&[tab], Place::NewWindow, 0.5),
                "alone in its window already"
            );
            let group = group_of(&l, ids[1]);
            l.move_tabs(&[tab], Place::Tab { group, index: 0 }, 0.5);
            assert_eq!(l.windows().count(), 0, "an emptied window goes away");
        }
        let all: Vec<TabId> = l
            .groups()
            .iter()
            .flat_map(|(_, g)| g.tabs().to_vec())
            .collect();
        assert_eq!(
            all,
            vec![view, ids[0], ids[1], ids[2]],
            "nothing lost or doubled"
        );
    }

    #[test]
    fn the_insert_index_counts_the_tabs_as_they_are_drawn() {
        let (mut l, _, ids) = with(&["a", "b", "c", "d"]);
        let group = group_of(&l, ids[0]);
        let mut go = |tab: usize, index: usize| {
            let changed = l.move_tabs(&[ids[tab]], Place::Tab { group, index }, 0.5);
            (changed, l.note_order())
        };
        let (a, b, c, d) = (ids[0], ids[1], ids[2], ids[3]);
        assert_eq!(go(0, 0), (false, vec![a, b, c, d]), "before itself");
        assert_eq!(go(0, 1), (false, vec![a, b, c, d]), "after itself");
        assert_eq!(go(0, 3), (true, vec![b, c, a, d]));
        assert_eq!(go(3, 0), (true, vec![d, b, c, a]));
        assert_eq!(go(3, usize::MAX), (true, vec![b, c, a, d]));
    }

    #[test]
    fn a_split_goes_beside_its_group_and_collapses_when_emptied() {
        let (mut l, _, ids) = with(&["a", "b", "c"]);
        split(&mut l, ids[1], ids[0], Side::Right);
        split(&mut l, ids[2], ids[1], Side::Top);
        assert_eq!(l.note_order(), vec![ids[0], ids[2], ids[1]]);
        let leaf = |t| {
            Box::new(DockNode::Leaf {
                tabs: vec![t],
                active: 0,
            })
        };
        assert_eq!(
            l.export(Area::Main),
            Some(DockNode::Split {
                vertical: false,
                fraction: 0.5,
                a: leaf(ids[0]),
                b: Box::new(DockNode::Split {
                    vertical: true,
                    fraction: 0.5,
                    a: leaf(ids[2]),
                    b: leaf(ids[1]),
                }),
            })
        );
        let group = group_of(&l, ids[0]);
        assert!(
            !l.move_tabs(
                &[ids[0]],
                Place::Split {
                    group,
                    side: Side::Left
                },
                0.5
            ),
            "a lone tab cannot split its own group"
        );
        l.remove(ids[2]);
        assert_eq!(l.groups().len(), 2);
        l.move_tabs(
            &[ids[0]],
            Place::Edge {
                area: Area::Main,
                side: Side::Bottom,
            },
            0.25,
        );
        assert_eq!(
            l.export(Area::Main),
            Some(DockNode::Split {
                vertical: true,
                fraction: 0.75,
                a: leaf(ids[1]),
                b: leaf(ids[0]),
            })
        );
    }

    #[test]
    fn a_whole_group_moves_with_its_shown_tab() {
        let (mut l, _, ids) = with(&["a", "b", "c", "d"]);
        split(&mut l, ids[2], ids[0], Side::Right);
        let target = group_of(&l, ids[2]);
        l.move_tabs(
            &[ids[3]],
            Place::Tab {
                group: target,
                index: 1,
            },
            0.5,
        );
        l.show(ids[2]);
        l.move_tabs(&[ids[2], ids[3]], Place::NewWindow, 0.5);
        let (area, g) = l.find(ids[2]).expect("moved");
        assert!(area.is_window());
        assert_eq!((g.tabs(), g.shown()), (&[ids[2], ids[3]][..], Some(ids[2])));
        assert_eq!(l.tabs_in(Area::Main), vec![ids[0], ids[1]]);
    }

    #[test]
    fn groups_keep_what_they_show_when_tabs_come_and_go() {
        let (mut l, mut t, ids) = with(&["x", "y", "z", "r"]);
        split(&mut l, ids[3], ids[0], Side::Right);
        l.show(ids[2]);
        t.tabs.remove(0);
        t.tabs.push(crate::tabs::Tab::new(99, PathBuf::from("n")));
        l.follow(&mut t);
        assert_eq!(l.note_order(), vec![ids[1], ids[2], ids[3], 99]);
        assert!(l.is_shown(ids[2]) && l.is_shown(ids[3]));
    }

    #[test]
    fn a_new_note_opens_in_the_main_area_when_its_neighbour_is_in_a_sidebar() {
        let (mut l, mut t, ids) = with(&["a", "b"]);
        l.move_tabs(&[ids[1]], Place::Area(Area::Left), 0.5);
        l.adopt_order(&mut t);
        t.active = Some(1);
        let i = t
            .open(&PathBuf::from("n"), true, false, ViewMode::Source)
            .index;
        let n = t.tabs[i].id;
        l.follow(&mut t);
        assert_eq!(l.area_of(n), Some(Area::Main));
        l.adopt_order(&mut t);
        assert_eq!(
            t.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            l.note_order()
        );
    }

    #[test]
    fn the_main_area_is_never_empty() {
        let (mut l, mut t, ids) = with(&["a"]);
        l.move_tabs(&[ids[0]], Place::Area(Area::Right), 0.5);
        l.follow(&mut t);
        let main = l.tabs_in(Area::Main);
        assert_eq!((main.len(), t.tabs.len()), (1, 2));
        assert!(t.tabs.iter().any(|x| x.id == main[0] && x.is_empty()));
        l.follow(&mut t);
        assert_eq!(t.tabs.len(), 2, "only once");
    }

    #[test]
    fn layouts_round_trip_and_every_change_moves_the_revision() {
        let (mut l, _, ids) = with(&["a", "b", "c", "d"]);
        let mut seen = vec![l.revision()];
        split(&mut l, ids[1], ids[0], Side::Right);
        seen.push(l.revision());
        l.move_tabs(&[ids[2]], Place::NewWindow, 0.5);
        seen.push(l.revision());
        l.move_tabs(&[ids[3]], Place::Area(Area::Right), 0.5);
        seen.push(l.revision());
        let Some(Node::Split { id, .. }) = l.root(Area::Main) else {
            panic!("split");
        };
        let id = *id;
        l.set_fraction(id, 0.3);
        seen.push(l.revision());
        assert!(seen.is_sorted_by(|a, b| a < b), "{seen:?}");
        l.show(ids[3]);
        assert_eq!(l.revision(), seen[4], "nothing exported changed");
        let mut back = Layout::default();
        for (area, _) in l.groups() {
            let n = l.export(area).expect("area");
            match area {
                Area::Window(_) => {
                    back.import_window(&n);
                }
                a if back.root(a).is_none() => back.import(a, &n),
                _ => {}
            }
        }
        assert_eq!(back.note_order(), l.note_order());
        assert_eq!(back.export(Area::Main), l.export(Area::Main));
        assert_eq!(back.export(Area::Right), l.export(Area::Right));
    }

    #[test]
    fn stepping_visits_every_group_once() {
        let (mut l, _, ids) = with(&["a", "b", "c"]);
        split(&mut l, ids[1], ids[0], Side::Right);
        l.move_tabs(&[ids[2]], Place::Area(Area::Left), 0.5);
        let start = group_of(&l, ids[0]);
        let mut at = start;
        let mut seen = Vec::new();
        for _ in 0..3 {
            at = l.step(at, true).expect("group");
            seen.push(at);
        }
        assert_eq!(seen.last(), Some(&start));
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 3);
        let next = l.step(start, true).expect("next");
        assert_eq!(l.step(next, false), Some(start));
    }
}
