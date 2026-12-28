#![doc = "SPDX-License-Identifier: MPL-2.0"]
#![doc = "Board tree ported from d2-rs-render 0.1.14, sampled_target_tree_with in src/lib.rs."]

use super::d2_scene::too_large;
use d2_rs_language::compiler::TweenSampling;
use d2_rs_render::BoardTransitions;
use d2_rs_render::target::TargetDiagram;
use d2_rs_render::target::transitions::{
    TransitionGraph, sample_board_transitions_with_fonts, sample_display_board_transitions,
};

const MAX_JSON: usize = 64 << 20;

pub struct Part {
    pub path: String,
    pub json: Vec<u8>,
    pub drawn: bool,
    pub graph: TransitionGraph,
}

pub fn all_poses(duration_ms: i64) -> u32 {
    let ms = u64::try_from(duration_ms).unwrap_or(0);
    u32::try_from(TweenSampling::Display.frame_count(ms)).unwrap_or(0)
}

pub fn has_marks(json: &[u8]) -> bool {
    let key = b"\"annotation\":";
    json.windows(key.len()).any(|w| w == key)
}

pub fn add_samples(json: &mut Vec<u8>, samples: &[Vec<u8>], duration_ms: i64) {
    json.pop();
    json.extend_from_slice(b",\"tweenFrames\":[");
    json.extend_from_slice(&samples.join(&b','));
    json.extend_from_slice(format!("],\"tweenDurationMS\":{duration_ms}}}").as_bytes());
}

pub fn admit(bytes: usize) -> Result<(), String> {
    if bytes > MAX_JSON {
        return Err(too_large());
    }
    Ok(())
}

pub fn keys(path: &str) -> Result<Vec<String>, String> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    d2_rs_language::parse_key(path.as_bytes())
        .ok()
        .and_then(|k| k.string_ida())
        .ok_or_else(|| format!("invalid board path {path:?}"))
}

struct Leaf {
    keys: Vec<String>,
    json: Vec<u8>,
    drawn: bool,
}

fn write(boards: &[Leaf], at: usize, out: &mut Vec<u8>) {
    let Leaf { keys, json, drawn } = &boards[at];
    out.extend_from_slice(&json[..json.len().saturating_sub(1)]);
    out.extend_from_slice(format!(",\"isFolderOnly\":{}", !drawn).as_bytes());
    if let Some(name) = keys.last() {
        out.extend_from_slice(format!(",\"name\":{}", serde_json::json!(name)).as_bytes());
    }
    for kind in ["layers", "scenarios", "steps"] {
        let below = |k: &[String]| k.len() == keys.len() + 2 && k.starts_with(keys);
        let children: Vec<usize> = (0..boards.len())
            .filter(|&i| below(&boards[i].keys) && boards[i].keys[keys.len()] == kind)
            .collect();
        for (n, &child) in children.iter().enumerate() {
            let before = [format!(",\"{kind}\":["), ",".into()];
            out.extend_from_slice(before[usize::from(n > 0)].as_bytes());
            write(boards, child, out);
        }
        if !children.is_empty() {
            out.push(b']');
        }
    }
    out.push(b'}');
}

pub fn tree(
    parts: Vec<Part>,
    transitions: Option<&BoardTransitions>,
    thinner: Option<u32>,
) -> Result<TargetDiagram, String> {
    let count = parts.len();
    let Some(t) = transitions else {
        let first = parts.first().map(|p| p.path.clone()).unwrap_or_default();
        let (frames, graphs): (Vec<_>, Vec<_>) = parts
            .into_iter()
            .map(|p| ((p.path.clone(), p.json, p.drawn), (p.path, p.graph)))
            .unzip();
        return d2_rs_render::sampled_display_target_tree(&first, &frames, graphs, None);
    };
    let (mut leaves, mut graphs) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for p in parts {
        let keys = keys(&p.path)?;
        graphs.push((keys.clone(), p.graph));
        leaves.push(Leaf {
            keys,
            json: p.json,
            drawn: p.drawn,
        });
    }
    let mut json = Vec::new();
    write(&leaves, 0, &mut json);
    drop(leaves);
    let mut tree = TargetDiagram::decode_json(&json)
        .map_err(|e| e.to_string())?
        .ok_or("null animation target")?;
    drop(json);
    tree.validate_render_target()?;
    let graph = TransitionGraph::tree(&[], graphs).unwrap_or_default();
    if let Some(n) = thinner {
        let limit = i64::try_from(count + n as usize * count).unwrap_or(i64::MAX);
        let (ms, fonts) = (t.duration_ms, &t.custom_fonts);
        sample_board_transitions_with_fonts(
            &mut tree,
            &graph,
            ms,
            limit,
            t.sketch,
            t.structural,
            fonts,
        )?;
    } else {
        sample_display_board_transitions(&mut tree, &graph, t)?;
    }
    if tree.has_annotation_boards() {
        tree.align_annotation_canvas()?;
    }
    Ok(tree)
}
