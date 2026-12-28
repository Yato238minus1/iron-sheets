#![doc = "SPDX-License-Identifier: MPL-2.0"]
#![doc = "What a layout engine can do, ported from d2-rs 0.1.14, src/layout_features.rs."]

use d2_rs_core::{Graph, NodeId, edge_abs_id};
use d2_rs_layout::EngineKind;
use iron_sheets_app_core::i18n::{fill, tr};
use std::collections::BTreeSet;

pub fn missing(engine: &EngineKind, graph: &Graph) -> Option<String> {
    let dagre = match engine {
        EngineKind::Dagre => true,
        EngineKind::Elk => false,
        _ => return None,
    };
    let say = |text: &str, name: &str| {
        let values = [("name", name), ("engine", engine.as_str())];
        Some(fill(text, &values))
    };
    let containers: BTreeSet<NodeId> = graph.nodes().filter_map(|(_, n)| n.parent).collect();
    for (id, n) in graph.nodes() {
        if n.constrained_x.is_some() || n.constrained_y.is_some() {
            return say(
                tr(
                    "{name} has a fixed place (top, left). The layout engine {engine} cannot keep it, only tala can.",
                ),
                &n.external_id,
            );
        }
        let sized = (n.fixed_width || n.fixed_height) && containers.contains(&id);
        let own = n.grid_rows.is_some() || n.grid_columns.is_some();
        if dagre && sized && !own && graph.sequence_v2_actor(id).is_none() {
            return say(
                tr(
                    "{name} holds other shapes and has a fixed width or height. The layout engine {engine} cannot keep it, elk and tala can.",
                ),
                &n.external_id,
            );
        }
        if n.near.is_some() {
            return say(
                tr(
                    "{name} is to stand near another shape. The layout engine {engine} cannot do that, only tala can.",
                ),
                &n.external_id,
            );
        }
    }
    let above = |id: NodeId| {
        let up = |n: &NodeId| graph.node(*n).and_then(|n| n.parent);
        std::iter::successors(up(&id), up)
    };
    let timed = |id| graph.root_sequence_diagram || above(id).any(|p| graph.is_sequence_diagram(p));
    let mut edges = graph.edges().filter(|_| dagre).filter(|(_, e)| {
        let ends = [e.source, e.target];
        ends.iter().any(|n| containers.contains(n)) && !ends.into_iter().any(timed)
    });
    edges.find_map(|(id, e)| {
        let (a, b) = (e.source, e.target);
        let inside = above(a).any(|p| p == b) || above(b).any(|p| p == a);
        (a == b || inside).then(|| {
            say(
                tr("{name} joins a shape that holds others with itself or with one of them. The layout engine {engine} cannot draw that well, elk and tala can."),
                &edge_abs_id(graph, id).unwrap_or_default(),
            )
        })?
    })
}
