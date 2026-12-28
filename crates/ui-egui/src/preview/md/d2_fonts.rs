use d2_rs_scenebuild::{
    BundledFallbackLimits, BundledFallbackResolver, FallbackFont, FallbackRequest, FallbackResolver,
};
use parking_lot::Mutex;
use resvg::usvg::fontdb::{Database, FaceInfo, ID, Style};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock};
use write_fonts::FontBuilder;
use write_fonts::read::{FontRef, TableProvider as _};
use write_fonts::tables::cmap::Cmap;
use write_fonts::types::{GlyphId, Tag};

const MAX_FONT_BYTES: usize = 32 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Look {
    weight: u16,
    italic: bool,
}

#[derive(Default)]
struct Known {
    faces: Vec<ID>,
    missing: BTreeSet<char>,
}

type Made = HashMap<(Look, Vec<char>), Vec<FallbackFont>>;

#[derive(Debug, Default)]
struct SystemFonts(Mutex<Made>);

pub fn resolver() -> Result<Arc<dyn FallbackResolver>, String> {
    let limits = BundledFallbackLimits {
        max_requested_runes: i64::MAX,
        max_bundled_bytes: 8 << 20,
        max_resolved_bytes: i64::MAX,
    };
    let next = Arc::new(SystemFonts::default());
    Ok(Arc::new(BundledFallbackResolver::new(Some(next), limits)?))
}

impl FallbackResolver for SystemFonts {
    fn resolve_fallbacks(&self, r: &FallbackRequest) -> Result<Vec<FallbackFont>, String> {
        static KNOWN: LazyLock<Mutex<HashMap<Look, Known>>> = LazyLock::new(Mutex::default);
        let style = r.style.to_lowercase();
        let look = Look {
            weight: match r.weight {
                0 if style.contains("semibold") => 600,
                0 if style.contains("bold") => 700,
                0 => 400,
                w => w.clamp(100, 900) as u16,
            },
            italic: style.contains("italic"),
        };
        let mut chars = r.runes.clone();
        chars.sort_unstable();
        chars.dedup();
        let key = (look, chars);
        if let Some(made) = self.0.lock().get(&key) {
            return Ok(made.clone());
        }
        let db = super::svgfonts::fonts();
        let found = choose(&db, KNOWN.lock().entry(look).or_default(), look, &key.1);
        let made: Vec<FallbackFont> = found
            .into_iter()
            .filter_map(|(id, chars)| {
                db.with_face_data(id, |data, index| font(data, index, look, &chars))?
            })
            .collect();
        self.0.lock().insert(key, made.clone());
        Ok(made)
    }
}

fn covered(db: &Database, id: ID, chars: &[char]) -> Vec<char> {
    db.with_face_data(id, |data, index| {
        let cmap = FontRef::from_index(data, index).ok()?.cmap().ok()?;
        let has = |c: &char| cmap.map_codepoint(*c).is_some_and(|g| g != GlyphId::NOTDEF);
        Some(chars.iter().copied().filter(has).collect())
    })
    .flatten()
    .unwrap_or_default()
}

const CHINESE: &[&str] = &["sc", "cn", "yahei"];
const JAPANESE: &[&str] = &["jp", "yugothic", "meiryo"];
const KOREAN: &[&str] = &["kr", "malgungothic"];

fn rank(f: &FaceInfo, look: Look, region: &[&str]) -> (bool, bool, u16, bool, String) {
    let name = f.post_script_name.to_lowercase();
    let family = name.split('-').next().unwrap_or_default();
    let special = ["mono", "serif", "mincho", "ming", "song"];
    (
        f.monospaced || special.iter().any(|s| name.contains(s)),
        (f.style != Style::Normal) != look.italic,
        f.weight.0.abs_diff(look.weight),
        !region.iter().any(|r| family.ends_with(r)),
        name,
    )
}

fn choose(db: &Database, known: &mut Known, look: Look, chars: &[char]) -> Vec<(ID, Vec<char>)> {
    let mut left = chars.to_vec();
    left.retain(|c| !known.missing.contains(c));
    let mut out = Vec::new();
    for &id in &known.faces {
        let has = covered(db, id, &left);
        if !has.is_empty() {
            left.retain(|c| !has.contains(c));
            out.push((id, has));
        }
    }
    if left.is_empty() {
        return out;
    }
    let any = |from: char, to: char| chars.iter().any(|c| (from..=to).contains(c));
    let region = if any('\u{3040}', '\u{30ff}') {
        JAPANESE
    } else if any('\u{ac00}', '\u{d7a3}') {
        KOREAN
    } else {
        CHINESE
    };
    let mut faces: Vec<(&FaceInfo, Vec<char>)> = db
        .faces()
        .map(|f| (f, covered(db, f.id, &left)))
        .filter(|(_, has)| !has.is_empty())
        .collect();
    faces.sort_by_cached_key(|(f, _)| rank(f, look, region));
    while let Some(best) = (0..faces.len()).rev().max_by_key(|&i| faces[i].1.len()) {
        let (face, has) = faces.remove(best);
        left.retain(|c| !has.contains(c));
        for (_, other) in &mut faces {
            other.retain(|c| !has.contains(c));
        }
        faces.retain(|(_, has)| !has.is_empty());
        known.faces.push(face.id);
        out.push((face.id, has));
    }
    known.missing.extend(left);
    out
}

fn stands_alone(c: char) -> bool {
    matches!(c,
        '\u{2e80}'..='\u{3098}' | '\u{309b}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff00}'..='\u{ffef}'
        | '\u{20000}'..='\u{3ffff}')
}

fn font(data: &[u8], index: u32, look: Look, chars: &[char]) -> Option<FallbackFont> {
    let made = |data: Arc<[u8]>, face_index| FallbackFont {
        name: "system font".into(),
        mime_type: "font/ttf".into(),
        data,
        face_index,
    };
    if chars.iter().copied().all(stands_alone)
        && let Some(small) = cut(data, index, look, chars)
    {
        return Some(made(small.into(), 0));
    }
    (data.len() <= MAX_FONT_BYTES).then_some(())?;
    Some(made(data.into(), u16::try_from(index).ok()?))
}

fn cut(data: &[u8], index: u32, look: Look, chars: &[char]) -> Option<Vec<u8>> {
    let whole = FontRef::from_index(data, index).ok()?;
    let cmap = whole.cmap().ok()?;
    let mut kept = subsetter::GlyphRemapper::new();
    let pairs: Vec<(char, GlyphId)> = chars
        .iter()
        .filter_map(|&c| {
            let glyph = u16::try_from(cmap.map_codepoint(c)?.to_u32()).ok()?;
            Some((c, GlyphId::new(kept.remap(glyph).into())))
        })
        .collect();
    let weight = (subsetter::Tag::new(b"wght"), f32::from(look.weight));
    let small = subsetter::subset_with_variations(data, index, &[weight], &kept).ok()?;
    let small = FontRef::new(&small).ok()?;
    let mut out = FontBuilder::new();
    out.add_table(&Cmap::from_mappings(pairs).ok()?).ok()?;
    let os2 = Tag::new(b"OS/2");
    if let Some(t) = whole.table_data(os2) {
        out.add_raw(os2, t.as_bytes());
    }
    Some(out.copy_missing_tables(small).build())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::usvg::fontdb::{Source, Stretch, Weight};

    const REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Lilex-Regular.otf");
    const BOLD: &[u8] = include_bytes!("../../../assets/fonts/Lilex-Bold.otf");
    const ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Lilex-Italic.otf");
    const SYMBOLS: &[u8] = include_bytes!("../../../assets/fonts/SymbolFallback-Subset.ttf");

    fn look(weight: u16, italic: bool) -> Look {
        Look { weight, italic }
    }

    #[test]
    fn a_plain_face_of_the_region_with_the_nearest_weight_comes_first() {
        let face = |name: &str, weight: u16| FaceInfo {
            id: ID::dummy(),
            source: Source::Binary(Arc::new([])),
            index: 0,
            families: Vec::new(),
            post_script_name: name.into(),
            style: Style::Normal,
            weight: Weight(weight),
            stretch: Stretch::Normal,
            monospaced: name.contains("Code"),
        };
        let mut all = [
            face("NotoSerifCJKsc-Bold", 700),
            face("NotoSansMonoCJKsc-Bold", 700),
            face("NotoSansCJKjp-Bold", 700),
            face("SourceHanCodeSC", 700),
            face("NotoSansCJKsc-Regular", 400),
            face("NotoSansCJKsc-Bold", 700),
        ];
        let order = |look, region, all: &mut [FaceInfo]| -> Vec<String> {
            all.sort_by_cached_key(|f| rank(f, look, region));
            all.iter()
                .take(3)
                .map(|f| f.post_script_name.clone())
                .collect()
        };
        assert_eq!(
            order(look(700, false), CHINESE, &mut all),
            [
                "NotoSansCJKsc-Bold",
                "NotoSansCJKjp-Bold",
                "NotoSansCJKsc-Regular"
            ]
        );
        assert_eq!(
            order(look(700, false), JAPANESE, &mut all)[..1],
            ["NotoSansCJKjp-Bold"]
        );
        assert_eq!(
            order(look(400, false), JAPANESE, &mut all)[..1],
            ["NotoSansCJKsc-Regular"]
        );
    }

    #[test]
    fn every_character_gets_one_font_and_the_scan_is_done_once() {
        let mut db = Database::new();
        for data in [SYMBOLS, REGULAR, BOLD, ITALIC] {
            db.load_font_data(data.to_vec());
        }
        let only = |here: &[u8], there: &[u8]| {
            let cmap = |d| FontRef::new(d).unwrap().cmap().unwrap();
            let (a, b) = (cmap(here), cmap(there));
            (' '..'\u{ffff}')
                .find(|c| a.map_codepoint(*c).is_some() && b.map_codepoint(*c).is_none())
                .unwrap()
        };
        let (letter, symbol) = (only(REGULAR, SYMBOLS), only(SYMBOLS, REGULAR));
        let chars = [letter, symbol, '\u{fdd0}'];
        let mut known = Known::default();
        let name = |id: ID| db.face(id).unwrap().post_script_name.clone();
        let found = choose(&db, &mut known, look(700, false), &chars);
        let bold = found.iter().find(|(_, has)| has.contains(&letter)).unwrap();
        assert_eq!(name(bold.0), "Lilex-Bold");
        let mut all: Vec<char> = found.iter().flat_map(|(_, has)| has.clone()).collect();
        all.sort_unstable();
        assert_eq!(all, [letter.min(symbol), letter.max(symbol)]);
        assert!(known.missing.contains(&'\u{fdd0}'));
        assert_eq!(known.faces.len(), 2);
        assert_eq!(choose(&db, &mut known, look(700, false), &chars), found);
        assert_eq!(known.faces.len(), 2);
        let slanted = choose(&db, &mut Known::default(), look(400, true), &[letter]);
        assert_eq!(name(slanted[0].0), "Lilex-Italic");
    }

    #[test]
    fn a_font_cut_down_keeps_its_characters_and_their_widths() {
        for data in [REGULAR, SYMBOLS] {
            let whole = FontRef::new(data).unwrap();
            let cmap = whole.cmap().unwrap();
            let own = ('!'..'\u{ffff}').filter(|c| cmap.map_codepoint(*c).is_some());
            let chars: Vec<char> = own.step_by(7).take(5).collect();
            assert_eq!(chars.len(), 5);
            let small = cut(data, 0, look(400, false), &chars).unwrap();
            assert!(small.len() * 10 < data.len(), "{}", small.len());
            let small = FontRef::new(&small).unwrap();
            for c in chars {
                let width = |f: &FontRef<'_>| {
                    let glyph = f.cmap().unwrap().map_codepoint(c).unwrap();
                    (glyph != GlyphId::NOTDEF).then(|| f.hmtx().unwrap().advance(glyph))
                };
                assert_eq!(width(&small), width(&whole), "{c}");
                assert!(width(&small).is_some(), "{c}");
            }
        }
    }

    #[test]
    fn an_emoji_comes_from_the_library_and_a_repeated_text_from_memory() {
        let r = FallbackRequest {
            runes: "🚀".chars().collect(),
            family: "SourceSansPro".into(),
            style: "bold".into(),
            weight: 700,
        };
        let found = resolver().unwrap().resolve_fallbacks(&r).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].data.len(), 4_991_984);
        let system = SystemFonts::default();
        let r = FallbackRequest {
            runes: "请求 مرحبا".chars().collect(),
            ..r
        };
        let (a, b) = (system.resolve_fallbacks(&r), system.resolve_fallbacks(&r));
        for (a, b) in a.unwrap().iter().zip(&b.unwrap()) {
            assert!(Arc::ptr_eq(&a.data, &b.data));
        }
    }
}
