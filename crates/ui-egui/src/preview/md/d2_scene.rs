#![doc = "SPDX-License-Identifier: MPL-2.0"]
#![doc = "Scene options and colours ported from d2-rs-export 0.1.14, src/paged_admission.rs."]

use super::d2_fonts;
use super::d2_ink;
use super::d2_layers::{Bitmaps, Layers};
use super::d2_limits::Code;
use super::d2_moving::Moving;
use super::d2_render::Drawing;
use super::d2_round;
use super::d2_spots::{Masks, thin_masks};
use d2_rs_core::CancellationToken;
use d2_rs_export::VideoSceneBuilder;
use d2_rs_raster::SceneDocument;
use d2_rs_render::ShapeTranslation;
use d2_rs_render::playback_icons::Schedules;
use d2_rs_render::target::TargetDiagram;
use d2_rs_scene::{Asset, AssetId, Node, Paint, PathCommand, Primitive, Stroke};
use d2_rs_scenebuild as sb;
use d2_rs_target::Diagram;
use iron_sheets_app_core::i18n::tr;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const MAX_BYTES: usize = 256 << 20;

#[cfg(test)]
thread_local! {
    pub static LIMIT: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_BYTES) };
}

pub fn too_large() -> String {
    tr("the diagram is too large").to_owned()
}

fn limit() -> usize {
    #[cfg(test)]
    let max = LIMIT.get();
    #[cfg(not(test))]
    let max = MAX_BYTES;
    max
}

pub type Assets = BTreeMap<AssetId, Asset>;
pub type Films = Vec<(AssetId, Arc<Moving>)>;

pub struct Scene {
    pub document: SceneDocument,
    pub matte: [u8; 4],
    pub footer: [u8; 4],
    pub animated: bool,
    pub layers: Option<Layers>,
    pub moves: bool,
    pub assets: Vec<AssetId>,
}

impl Scene {
    pub fn lend<R>(
        &mut self,
        assets: &mut Assets,
        paint: impl FnOnce(&mut SceneDocument) -> R,
    ) -> R {
        for id in &self.assets {
            if let Some(a) = assets.remove(id) {
                self.document.assets.insert(id.clone(), a);
            }
        }
        let r = paint(&mut self.document);
        assets.append(&mut self.document.assets);
        r
    }
}

#[derive(Debug)]
struct Pictures(HashMap<String, sb::ImageResource>);

impl sb::ImageResolver for Pictures {
    fn resolve(&self, source: &str) -> Result<Option<sb::ImageResource>, sb::ImageResolveError> {
        match self.0.get(source) {
            Some(r) => Ok(Some(r.clone())),
            None => Err(sb::ImageResolveError {
                unavailable: true,
                message: "image unavailable".into(),
            }),
        }
    }
}

pub fn imported(picture: sb::ImageResource, drawn: bool) -> Option<(AssetId, Asset)> {
    let shape = serde_json::json!({
        "id": "p", "type": "image", "width": 8, "height": 8, "opacity": 1, "icon": {"Path": "p"},
    });
    let board: Diagram = serde_json::from_value(serde_json::json!({"shapes": [shape]})).ok()?;
    let options = options(HashMap::from([("p".into(), picture)])).ok()?;
    let mut document = sb::build(&board, &options).ok()?;
    if drawn {
        d2_rs_raster::render(&document, &VideoSceneBuilder::frame_options(1)).ok()?;
    }
    document.assets.pop_first()
}

pub struct Builder {
    options: sb::Options,
    code: Code,
    colors: BTreeMap<String, String>,
    json: Vec<u8>,
    pub assets: Assets,
    pub bitmaps: Bitmaps,
    pub films: Films,
    pub asset_bytes: usize,
    pub node_bytes: usize,
}

fn options(pictures: HashMap<String, sb::ImageResource>) -> Result<sb::Options, String> {
    const MANY: i64 = i64::MAX >> 8;
    Ok(sb::Options {
        scale: Some(1.0),
        max_nodes: 1_000_000,
        max_path_commands: 10_000_000,
        sketch_budget: sb::SketchBudget {
            max_operation_sets: 1_000_000,
            max_operations: 10_000_000,
            max_path_commands: 10_000_000,
        },
        link_budget: sb::LinkBudget {
            max_regions: 4096,
            max_string_bytes: 1 << 20,
        },
        assets: Some(sb::AssetOptions {
            resolver_impl: Some(Arc::new(Pictures(pictures))),
            svg_import_limits: sb::SvgImportLimits {
                max_decoded_raster_bytes: 1 << 20,
                max_bytes: 256 << 10,
                max_depth: 32,
                max_elements: 2048,
                max_attributes: 4096,
                max_attribute_bytes: 256 << 10,
                max_path_commands: 16384,
                max_transform_functions: 512,
                max_use_depth: 8,
                max_resources: 512,
            },
            svg_import_budget: sb::SvgImportBudget {
                max_source_bytes: MANY,
                max_elements: MANY,
                max_attributes: MANY,
                max_attribute_bytes: MANY,
                max_path_commands: MANY,
                max_transform_functions: MANY,
                max_declared_resources: MANY,
                max_expanded_use_instances: MANY,
            },
            ..Default::default()
        }),
        fonts: Some(sb::FontFallbackOptions {
            resolver_impl: Some(d2_fonts::resolver()?),
            max_assets: 64,
            max_bytes: 64 << 20,
            max_runes_per_text: 100_000,
            max_total_runes: 10_000_000,
            max_coverage_checks: 50_000_000,
            max_font_faces_per_text: 64,
            max_shaping_runs: 100_000,
            max_shaped_glyphs: 10_000_000,
            ..Default::default()
        }),
        ..Default::default()
    })
}

impl Builder {
    pub fn new(d: &Drawing, cancel: &CancellationToken) -> Result<Self, String> {
        let colors = d.options.theme_overrides.clone();
        let lower: BTreeMap<String, &String> = colors
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect();
        let overrides = serde_json::to_value(lower).and_then(serde_json::from_value);
        let boards = d.boards.iter().filter(|b| b.drawn);
        let pictures = d.pictures.iter();
        let stand_ins = pictures
            .clone()
            .map(|(k, p)| (k.clone(), p.stand_in.clone()));
        let bitmaps: Bitmaps = pictures
            .clone()
            .filter_map(|(_, p)| Some((p.id.clone(), p.levels.clone()?)))
            .collect();
        let films: Films = pictures
            .clone()
            .filter_map(|(_, p)| Some((p.id.clone(), p.moving.clone()?)))
            .collect();
        let raw = bitmaps.values().flat_map(|l| l.iter());
        let assets: Assets = pictures
            .map(|(_, p)| (p.id.clone(), p.asset.clone()))
            .collect();
        Ok(Self {
            options: sb::Options {
                pad: Some(d.options.pad as i64),
                center: Some(d.options.center),
                theme_id: d.options.theme_id,
                theme_overrides: Some(overrides.map_err(|e| e.to_string())?),
                sketch: d.sketch,
                appendix: d.options.force_appendix,
                ..options(stand_ins.collect())?
            },
            code: Code::new(boards.map(|b| &b.diagram), cancel),
            colors,
            json: Vec::new(),
            asset_bytes: assets.values().map(size).sum::<usize>()
                + raw.map(|l| l.as_raw().len()).sum::<usize>()
                + films.iter().map(|f| f.1.weight()).sum::<usize>(),
            assets,
            bitmaps,
            films,
            node_bytes: 0,
        })
    }

    fn color(&self, fill: &str) -> [u8; 4] {
        let theme = d2_rs_core::theme::palette(self.options.theme_id.unwrap_or(0));
        let own = self.colors.get(fill).map(String::as_str);
        let paint = own
            .or_else(|| theme.and_then(|t| d2_rs_core::theme::resolve_color(t, fill)))
            .unwrap_or(fill);
        d2_rs_math::svg_color::parse_rgba(paint)
            .filter(|c| c[3] == 255)
            .unwrap_or([255; 4])
    }

    pub fn build(
        &mut self,
        board: &TargetDiagram,
        bounds: Option<[i64; 4]>,
        tracks: Option<&HashMap<String, ShapeTranslation>>,
        icons: Option<&Schedules<'_>>,
    ) -> Result<Scene, String> {
        let left = limit().saturating_sub(self.asset_bytes + self.node_bytes);
        let most = |size: usize| i64::try_from((left / size).max(1)).unwrap_or(i64::MAX);
        self.options.max_nodes = most(size_of::<Node>());
        self.options.max_path_commands = most(size_of::<PathCommand>());
        self.options.sketch_budget.max_path_commands = most(size_of::<PathCommand>());
        self.json.clear();
        board
            .write_gif_scene_json(&mut self.json)
            .map_err(|e| e.to_string())?;
        let mut diagram: Diagram = serde_json::from_slice(&self.json).map_err(|e| e.to_string())?;
        d2_round::give_back(&mut diagram);
        let lines = diagram.connections.iter_mut().flatten();
        for c in lines.filter(|c| !c.has_label()) {
            c.tooltip.clear();
            c.link.clear();
        }
        self.code.prepare(&mut diagram)?;
        let mut document = sb::build_playback_with_icons(
            &diagram,
            &self.options,
            bounds,
            tracks,
            Some(board),
            icons,
        )
        .map_err(|e| {
            let e = e.to_string();
            if e.contains("exceeds limit") {
                too_large()
            } else {
                e
            }
        })?;
        document.links = None;
        if let Some(root) = document.root.as_deref_mut() {
            d2_round::trace(root, &diagram);
            d2_ink::wash(root, d2_ink::wash_radius(self.options.theme_id));
        }
        let ink = d2_ink::of(diagram.root.classes.as_ref());
        let mut shapes = diagram.shapes().iter();
        if (ink.is_some() || shapes.any(|s| d2_ink::wanted(s.classes.as_ref())))
            && let Some(root) = document.root.as_deref_mut()
        {
            d2_ink::paint(root, ink);
        }
        if let Some(root) = document.root.as_deref_mut() {
            thin_masks(root, &mut Masks::new());
        }
        self.node_bytes += document.root.as_deref_mut().map_or(0, trimmed);
        let assets = std::mem::take(&mut document.assets);
        let ids = assets.keys().cloned().collect();
        for (id, a) in assets {
            if !self.assets.contains_key(&id) {
                self.asset_bytes += size(&a);
                self.assets.insert(id, a);
            }
        }
        if self.asset_bytes + self.node_bytes > limit() {
            return Err(too_large());
        }
        let fill = &diagram.root.fill;
        let matte = self.color(fill);
        let legend = diagram.legend.iter();
        Ok(Scene {
            matte,
            footer: if fill.contains("gradient(") {
                self.color("N7")
            } else {
                matte
            },
            animated: diagram.shapes().iter().any(|s| s.animated)
                || diagram.connections().iter().any(|c| c.animated)
                || legend
                    .clone()
                    .flat_map(|l| l.shapes.iter().flatten())
                    .any(|s| s.animated)
                || legend
                    .flat_map(|l| l.connections.iter().flatten())
                    .any(|c| c.animated),
            document,
            layers: None,
            moves: false,
            assets: ids,
        })
    }
}

fn size(a: &Asset) -> usize {
    match a {
        Asset::FontAsset { data, .. } | Asset::RasterAsset { data, .. } => data.len(),
        Asset::VectorAsset { root, .. } => root.as_deref().map_or(0, weight),
    }
}

fn trimmed(n: &mut Node) -> usize {
    match &mut n.primitive {
        Some(Primitive::Path(p)) => p.commands.shrink_to_fit(),
        Some(Primitive::TextRun(t)) => t.glyphs.iter_mut().for_each(Vec::shrink_to_fit),
        _ => {}
    }
    n.children.iter_mut().for_each(Vec::shrink_to_fit);
    let below = n.children.iter_mut().flatten().map(trimmed);
    below.sum::<usize>() + own(n)
}

fn weight(n: &Node) -> usize {
    n.children.iter().flatten().map(weight).sum::<usize>() + own(n)
}

fn own(n: &Node) -> usize {
    fn size<T>(v: &Vec<T>) -> usize {
        v.capacity() * size_of::<T>()
    }
    let shared = |r: Option<&Arc<Node>>| r.map_or(0, |r| weight(r) / Arc::strong_count(r));
    let paint = |p: &Option<Paint>| match p {
        Some(Paint::PatternPaint(p)) => shared(p.root.as_ref()),
        _ => 0,
    };
    let line = |s: &Option<Stroke>| s.as_ref().map_or(0, |s| paint(&s.paint));
    let drawn = match &n.primitive {
        Some(Primitive::Rect(r)) => paint(&r.fill) + line(&r.stroke),
        Some(Primitive::Ellipse(e)) => paint(&e.fill) + line(&e.stroke),
        Some(Primitive::Path(p)) => size(&p.commands) + paint(&p.fill) + line(&p.stroke),
        Some(Primitive::TextRun(t)) => {
            let glyphs = t.glyphs.iter();
            let names = glyphs.clone().flatten().map(|g| g.asset.capacity());
            t.text.capacity() + names.sum::<usize>() + glyphs.map(size).sum::<usize>()
        }
        _ => 0,
    };
    let tracks = n.animations.iter().flatten();
    let tracks = tracks.filter_map(|t| t.keyframes.as_ref());
    let tracks = tracks.map(|k| size_of_val(&k[..]) / Arc::strong_count(k));
    n.id.capacity()
        + n.children.as_ref().map_or(0, size)
        + n.clip.as_ref().map_or(0, |c| size(&c.path.commands))
        + shared(n.mask.as_ref().and_then(|m| m.root.as_ref()))
        + tracks.sum::<usize>()
        + drawn
}
