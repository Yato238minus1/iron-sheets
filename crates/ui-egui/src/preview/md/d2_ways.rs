use super::d2_picture::board_link;
use super::d2_render::Board;
use super::d2_tree;
use d2_rs_render::VideoLayerRoute;
use d2_rs_render::target::TargetDiagram;
use d2_rs_render::target::playback::PlaybackFrame;
use d2_rs_target::Diagram;
use std::collections::{BTreeSet, HashMap, HashSet};

const MAX_LINKS: usize = 4096;

#[derive(Default)]
pub struct Ways {
    pub links: Vec<((usize, usize), Option<VideoLayerRoute>)>,
    pub sequence: Vec<usize>,
}

fn layer(board: &[String]) -> &[String] {
    let mut kinds = board.chunks(2);
    let end = kinds.rposition(|k| k[0] == "layers").map_or(0, |i| i + 1);
    &board[..end * 2]
}

fn linked(d: &Diagram) -> impl Iterator<Item = &str> {
    let shapes = d.shapes().iter().map(|s| s.link.as_str());
    shapes.chain(d.connections().iter().map(|c| c.link.as_str()))
}

pub fn ways(
    root: &TargetDiagram,
    frames: &[PlaybackFrame<'_>],
    rests: &[usize],
    drawn: &[Board],
) -> Ways {
    let keys = |path: &str| d2_tree::keys(path).unwrap_or_default();
    let drawn = drawn.iter().filter(|b| b.drawn).take(rests.len());
    let drawn: Vec<&Board> = drawn.collect();
    let boards: Vec<Vec<String>> = drawn.iter().map(|b| keys(&b.path)).collect();
    let at: HashMap<&[String], usize> = boards.iter().zip(0..).map(|(b, i)| (&**b, i)).collect();
    let mut found: HashMap<&str, Option<usize>> = HashMap::new();
    let mut pairs = BTreeSet::new();
    for (from, board) in drawn.iter().enumerate() {
        for href in linked(&board.diagram) {
            let to = *found
                .entry(href)
                .or_insert_with(|| at.get(&*keys(board_link(href)?)).copied());
            if let Some(to) = to.filter(|to| *to != from && pairs.len() < MAX_LINKS) {
                pairs.insert((from, to));
            }
        }
    }
    let enters = |to: usize| {
        let grows = frames[rests[to]].diagram.has_tween_samples();
        let layer = at.get(layer(&boards[to])).filter(|_| grows);
        rests[*layer.unwrap_or(&to)]
    };
    let ends = pairs.iter().flat_map(|(a, b)| [rests[*a], enters(*b)]);
    let list: Vec<usize> = ends.chain(rests.iter().copied()).collect();
    let listed: Vec<PlaybackFrame<'_>> = list.iter().map(|i| frames[*i]).collect();
    let mut routes = d2_rs_render::video_layer_departures(root, &listed, &[]);
    let mut opened: HashSet<&[String]> = HashSet::new();
    let mut links = Vec::with_capacity(pairs.len());
    for (n, (from, to)) in pairs.into_iter().enumerate() {
        let mut route = routes.get_mut(n * 2).and_then(Option::take);
        if let Some(legs) = route.as_mut().map(|r| &mut r.legs) {
            for leg in legs.iter_mut() {
                (leg.from, leg.to) = (list[leg.from], list[leg.to]);
            }
            if let Some(last) = legs.last_mut() {
                last.to = rests[to];
                opened.insert(layer(&boards[if last.inward { to } else { from }]));
            }
        }
        links.push(((from, to), route));
    }
    let mut known: HashMap<&[String], usize> = HashMap::new();
    let sequence = boards
        .iter()
        .map(|b| {
            let above = (0..=b.len() / 2).rev().map(|n| &b[..n * 2]);
            let first = above.clone().find(|b| opened.contains(b));
            let next = known.len();
            *known.entry(first.unwrap_or_default()).or_insert(next)
        })
        .collect();
    Ways { links, sequence }
}
