use crate::platform::Waker;
use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::FileKind;
use iron_sheets_core::index::{Index, NoteId};
use parking_lot::RwLock;
use rustc_hash::{FxHashMap, FxHashSet};
use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

pub const BLACK_HOLE_RADIUS: f32 = 0.20;
pub const INNER_ORBIT_RADIUS: f32 = 0.68;
pub const OUTER_ORBIT_RADIUS: f32 = 3.80;

const ARM_COUNT: usize = 4;
const RELAX_ITERS: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    Sun,
    Planet,
    Moon,
    RogueStar,
}

impl BodyKind {
    pub fn as_f32(self) -> f32 {
        match self {
            Self::Sun => 0.0,
            Self::Planet => 1.0,
            Self::Moon => 2.0,
            Self::RogueStar => 3.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SolarSystem {
    pub sun_idx: usize,
    pub sys_radius: f32,
    pub sys_angle: f32,
    pub sys_height: f32,
    pub sys_speed: f32,
    pub sys_phase: f32,
    pub tilt: f32,
    pub orbit_radii: Vec<f32>,
    pub color: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct StarNode {
    pub path: PathBuf,
    pub label: String,
    pub rel: String,
    pub kind: FileKind,
    pub in_links: u32,
    pub out_links: u32,
    pub radius: f32,
    pub base_angle: f32,
    pub height: f32,
    pub angular_speed: f32,
    pub phase: f32,
    pub size: f32,
    pub color: [f32; 3],
    pub body_kind: BodyKind,
    pub system_id: Option<usize>,
    pub sys_radius: f32,
    pub sys_angle: f32,
    pub sys_height: f32,
    pub sys_speed: f32,
    pub local_radius: f32,
    pub local_angle: f32,
    pub local_speed: f32,
    pub local_tilt: f32,
    pub moon_parent_local_radius: f32,
    pub moon_parent_local_angle: f32,
    pub moon_parent_local_speed: f32,
    pub has_ring: bool,
    pub solar_size: f32,
    pub solar_color: [f32; 3],
}

impl StarNode {
    pub fn degree(&self) -> u32 {
        self.in_links.saturating_add(self.out_links)
    }

    pub fn position(&self, time: f32) -> [f32; 3] {
        star_position(
            self.radius,
            self.base_angle,
            self.height,
            self.angular_speed,
            self.phase,
            time,
        )
    }

    #[inline]
    pub fn solar_orbit_tuple(&self) -> (f32, f32, f32, f32, f32, f32) {
        match self.body_kind {
            BodyKind::Moon => (
                self.moon_parent_local_radius,
                self.moon_parent_local_angle,
                self.moon_parent_local_speed,
                self.local_radius,
                self.local_angle,
                self.local_speed,
            ),
            BodyKind::Planet => (
                self.local_radius,
                self.local_angle,
                self.local_speed,
                0.0,
                0.0,
                0.0,
            ),
            BodyKind::Sun | BodyKind::RogueStar => (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        }
    }

    pub fn solar_position(&self, time: f32) -> [f32; 3] {
        let (pr, pa, ps, mr, ma, ms) = self.solar_orbit_tuple();
        solar_position(
            self.sys_radius,
            self.sys_angle,
            self.sys_height,
            self.sys_speed,
            self.phase,
            self.local_tilt,
            pr,
            pa,
            ps,
            mr,
            ma,
            ms,
            time,
        )
    }

    pub fn position_blended(&self, time: f32, solar_mix: f32) -> [f32; 3] {
        let g = self.position(time);
        if solar_mix <= 0.0 {
            return g;
        }
        let s = self.solar_position(time);
        if solar_mix >= 1.0 {
            return s;
        }
        let t = solar_mix.clamp(0.0, 1.0);
        [
            g[0] + (s[0] - g[0]) * t,
            g[1] + (s[1] - g[1]) * t,
            g[2] + (s[2] - g[2]) * t,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GalaxyEdge {
    pub from: u32,
    pub to: u32,
}

#[derive(Debug, Clone)]
pub struct GalaxyGraph {
    pub generation: u64,
    pub nodes: Vec<StarNode>,
    pub edges: Vec<GalaxyEdge>,
    pub hub_order: Vec<usize>,
    pub neighbors: Vec<Vec<u32>>,
    pub solar_systems: Vec<SolarSystem>,
}

impl GalaxyGraph {
    pub fn empty(generation: u64) -> Self {
        Self {
            generation,
            nodes: Vec::new(),
            edges: Vec::new(),
            hub_order: Vec::new(),
            neighbors: Vec::new(),
            solar_systems: Vec::new(),
        }
    }
}

#[inline]
pub fn star_position(
    radius: f32,
    base_angle: f32,
    height: f32,
    angular_speed: f32,
    phase: f32,
    time: f32,
) -> [f32; 3] {
    let a = base_angle + angular_speed * time;
    let y = height + 0.018 * (time * 0.65 + phase).sin();
    [radius * a.cos(), y, radius * a.sin()]
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn solar_position(
    sys_radius: f32,
    sys_angle: f32,
    sys_height: f32,
    sys_speed: f32,
    phase: f32,
    tilt: f32,
    planet_r: f32,
    planet_angle: f32,
    planet_speed: f32,
    moon_r: f32,
    moon_angle: f32,
    moon_speed: f32,
    time: f32,
) -> [f32; 3] {
    let a_sys = sys_angle + sys_speed * time;
    let sun_y = sys_height + 0.015 * (time * 0.55 + phase).sin();
    let p_ang = planet_angle + planet_speed * time;
    let px = planet_r * p_ang.cos();
    let pz = planet_r * p_ang.sin();
    let py_tilt = -pz * tilt.sin();
    let pz_tilt = pz * tilt.cos();
    let m_ang = moon_angle + moon_speed * time;
    let mx = moon_r * m_ang.cos();
    let my = moon_r * 0.24 * (m_ang * 1.3).sin();
    let mz = moon_r * m_ang.sin();
    [
        sys_radius * a_sys.cos() + px + mx,
        sun_y + py_tilt + my,
        sys_radius * a_sys.sin() + pz_tilt + mz,
    ]
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn unit_f32(h: u64) -> f32 {
    ((h >> 40) as f32) / ((1u64 << 24) as f32)
}

fn signed_f32(h: u64) -> f32 {
    unit_f32(h) * 2.0 - 1.0
}

fn folder_key(rel: &str) -> &str {
    rel.split('/').next().unwrap_or("")
}

fn wrap_angle(a: f32) -> f32 {
    let r = a.rem_euclid(TAU);
    if r < 0.0 { r + TAU } else { r }
}

fn angle_diff(from: f32, to: f32) -> f32 {
    let mut d = (to - from).rem_euclid(TAU);
    if d > PI {
        d -= TAU;
    }
    d
}

fn star_color(
    kind: FileKind,
    degree: u32,
    arm: usize,
    is_orphan: bool,
    jitter: f32,
) -> [f32; 3] {
    if is_orphan {
        let b = 0.72 + jitter * 0.14;
        return match kind {
            FileKind::Typst => [0.56 * b, 0.84 * b, 0.90 * b],
            _ => [0.68 * b, 0.76 * b, 0.96 * b],
        };
    }
    if degree >= 6 {
        let w = ((degree as f32 - 5.0) / 14.0).clamp(0.0, 1.0);
        return [1.0, 0.86 + 0.12 * w, 0.64 + 0.32 * w];
    }
    let palette = match kind {
        FileKind::Typst => [
            [0.36, 0.96, 0.82],
            [0.44, 0.90, 0.98],
            [0.58, 0.98, 0.72],
            [0.42, 0.84, 0.96],
        ],
        _ => [
            [0.56, 0.86, 1.00],
            [0.78, 0.66, 1.00],
            [1.00, 0.76, 0.48],
            [0.48, 0.94, 0.92],
        ],
    };
    let base = palette[arm % palette.len()];
    let boost = 0.88 + 0.12 * jitter;
    [
        (base[0] * boost).min(1.0),
        (base[1] * boost).min(1.0),
        (base[2] * boost).min(1.0),
    ]
}

pub fn build_galaxy(ix: &Index) -> GalaxyGraph {
    let generation = ix.generation();
    let mut metas: Vec<_> = ix.notes().collect();
    if metas.is_empty() {
        return GalaxyGraph::empty(generation);
    }
    metas.sort_by(|a, b| a.rel.cmp(&b.rel).then_with(|| a.path.cmp(&b.path)));

    let mut id_to_idx: FxHashMap<NoteId, u32> =
        FxHashMap::with_capacity_and_hasher(metas.len(), Default::default());
    for (idx, m) in metas.iter().enumerate() {
        id_to_idx.insert(m.id, idx as u32);
    }

    let n = metas.len();
    let mut in_links = vec![0u32; n];
    let mut out_links = vec![0u32; n];
    let mut neighbors = vec![Vec::<u32>::new(); n];
    let mut edges = Vec::new();
    let mut seen_pairs: FxHashSet<(u32, u32)> = FxHashSet::default();

    for (from_idx, m) in metas.iter().enumerate() {
        let from_u = from_idx as u32;
        for link in &m.links {
            if let Some(target_id) = ix.resolve(&link.target, Some(&m.path)) {
                if let Some(&to_u) = id_to_idx.get(&target_id) {
                    if to_u == from_u {
                        continue;
                    }
                    let pair = if from_u < to_u {
                        (from_u, to_u)
                    } else {
                        (to_u, from_u)
                    };
                    if seen_pairs.insert(pair) {
                        edges.push(GalaxyEdge {
                            from: from_u,
                            to: to_u,
                        });
                        neighbors[from_u as usize].push(to_u);
                        neighbors[to_u as usize].push(from_u);
                    }
                    out_links[from_idx] = out_links[from_idx].saturating_add(1);
                    in_links[to_u as usize] = in_links[to_u as usize].saturating_add(1);
                }
            }
        }
    }

    let mut hub_order: Vec<usize> = (0..n).collect();
    hub_order.sort_by(|&a, &b| {
        let da = in_links[a].saturating_add(out_links[a]);
        let db = in_links[b].saturating_add(out_links[b]);
        db.cmp(&da).then_with(|| metas[a].rel.cmp(&metas[b].rel))
    });

    let connected_count = hub_order
        .iter()
        .take_while(|&&i| in_links[i].saturating_add(out_links[i]) > 0)
        .count();
    let mut rank_of = vec![0usize; n];
    for (rank, &idx) in hub_order.iter().enumerate() {
        rank_of[idx] = rank;
    }

    let mut radii = vec![0.0f32; n];
    let mut angles = vec![0.0f32; n];
    let mut arms = vec![0usize; n];
    let mut hashes = vec![0u64; n];

    for (i, m) in metas.iter().enumerate() {
        let deg = in_links[i].saturating_add(out_links[i]);
        let h1 = mix64(fnv1a(m.rel.as_bytes()) ^ (m.root as u64).wrapping_mul(0x517c_c1b7));
        let h2 = mix64(h1);
        let h3 = mix64(h2);
        hashes[i] = h3;
        let arm_seed = fnv1a(folder_key(&m.rel).as_bytes()) ^ (m.root as u64);
        let arm = (mix64(arm_seed) as usize) % ARM_COUNT;
        arms[i] = arm;

        let r = if deg > 0 {
            let denom = (connected_count.max(2) - 1) as f32;
            let frac = (rank_of[i] as f32 / denom).clamp(0.0, 1.0);
            let jitter = signed_f32(h1) * 0.18;
            (0.76 + frac.powf(0.75) * 2.15 + jitter).clamp(INNER_ORBIT_RADIUS, 3.15)
        } else {
            let jitter = unit_f32(h1);
            2.35 + jitter * (OUTER_ORBIT_RADIUS - 2.35 - 0.10)
        };
        radii[i] = r;

        let arm_base = (arm as f32) * (TAU / ARM_COUNT as f32);
        let spread = if deg > 0 {
            signed_f32(h2) * (0.20 + r * 0.14)
        } else {
            signed_f32(h2) * 0.95
        };
        angles[i] = wrap_angle(arm_base + r * 1.45 + spread);
    }

    if !edges.is_empty() {
        let mut sum_dr = vec![0.0f32; n];
        let mut sum_da = vec![0.0f32; n];
        let mut counts = vec![0u32; n];
        for _ in 0..RELAX_ITERS {
            sum_dr.fill(0.0);
            sum_da.fill(0.0);
            counts.fill(0);
            for e in &edges {
                let a = e.from as usize;
                let b = e.to as usize;
                let dr = radii[b] - radii[a];
                let da = angle_diff(angles[a], angles[b]);
                sum_dr[a] += dr;
                sum_dr[b] -= dr;
                sum_da[a] += da;
                sum_da[b] -= da;
                counts[a] += 1;
                counts[b] += 1;
            }
            for i in 0..n {
                if counts[i] == 0 {
                    continue;
                }
                let inv = 0.24 / (counts[i] as f32);
                radii[i] = (radii[i] + sum_dr[i] * inv).clamp(INNER_ORBIT_RADIUS, OUTER_ORBIT_RADIUS);
                angles[i] = wrap_angle(angles[i] + sum_da[i] * inv);
            }
        }
    }

    let mut nodes = Vec::with_capacity(n);
    for (i, m) in metas.into_iter().enumerate() {
        let deg = in_links[i].saturating_add(out_links[i]);
        let r = radii[i].clamp(INNER_ORBIT_RADIUS, OUTER_ORBIT_RADIUS);
        let h4 = mix64(hashes[i]);
        let h5 = mix64(h4);
        let sigma_y = 0.06 + 0.24 * (-r * 0.65).exp();
        let height = signed_f32(h4) * sigma_y;
        let angular_speed = 0.24 / (r.powf(0.85) + 0.30);
        let phase = unit_f32(h5) * TAU;
        let size = 0.032 + 0.050 * ((deg as f32).ln_1p() / 3.8).min(1.0);
        let color = star_color(m.kind, deg, arms[i], deg == 0, unit_f32(hashes[i]));
        let label = m
            .title
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map_or_else(|| m.stem.clone(), str::to_owned);

        nodes.push(StarNode {
            path: m.path.clone(),
            label,
            rel: m.rel.clone(),
            kind: m.kind,
            in_links: in_links[i],
            out_links: out_links[i],
            radius: r,
            base_angle: angles[i],
            height,
            angular_speed,
            phase,
            size,
            color,
            body_kind: BodyKind::RogueStar,
            system_id: None,
            sys_radius: r,
            sys_angle: angles[i],
            sys_height: height,
            sys_speed: angular_speed,
            local_radius: 0.0,
            local_angle: 0.0,
            local_speed: 0.0,
            local_tilt: 0.0,
            moon_parent_local_radius: 0.0,
            moon_parent_local_angle: 0.0,
            moon_parent_local_speed: 0.0,
            has_ring: false,
            solar_size: size,
            solar_color: color,
        });
    }

    let solar_systems = assign_solar_systems(&mut nodes, &hub_order, &neighbors, &hashes);

    GalaxyGraph {
        generation,
        nodes,
        edges,
        hub_order,
        neighbors,
        solar_systems,
    }
}

fn sun_color(hash: u64) -> [f32; 3] {
    const PALETTE: [[f32; 3]; 5] = [
        [1.00, 0.88, 0.46],
        [1.00, 0.72, 0.36],
        [0.98, 0.94, 0.78],
        [0.64, 0.82, 1.00],
        [1.00, 0.58, 0.38],
    ];
    PALETTE[(hash as usize) % PALETTE.len()]
}

fn planet_color(hash: u64) -> [f32; 3] {
    const PALETTE: [[f32; 3]; 7] = [
        [0.34, 0.78, 0.98],
        [0.92, 0.64, 0.38],
        [0.90, 0.46, 0.42],
        [0.42, 0.88, 0.68],
        [0.64, 0.86, 0.96],
        [0.74, 0.56, 0.98],
        [0.96, 0.80, 0.52],
    ];
    PALETTE[((hash >> 8) as usize) % PALETTE.len()]
}

struct ProtoSystem {
    sun_idx: usize,
    planets: Vec<(usize, Vec<usize>)>,
}

fn assign_solar_systems(
    nodes: &mut [StarNode],
    hub_order: &[usize],
    neighbors: &[Vec<u32>],
    hashes: &[u64],
) -> Vec<SolarSystem> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut assigned = vec![false; n];
    let mut protos: Vec<ProtoSystem> = Vec::new();

    for &sun in hub_order {
        if assigned[sun] || nodes[sun].degree() < 2 {
            continue;
        }
        let mut adj: Vec<usize> = neighbors[sun]
            .iter()
            .map(|&v| v as usize)
            .filter(|&v| !assigned[v])
            .collect();
        adj.sort_by(|&a, &b| {
            nodes[b]
                .degree()
                .cmp(&nodes[a].degree())
                .then_with(|| nodes[a].rel.cmp(&nodes[b].rel))
        });
        if adj.is_empty() {
            continue;
        }
        assigned[sun] = true;
        let mut planets: Vec<(usize, Vec<usize>)> = Vec::new();
        for p in adj.into_iter().take(10) {
            if assigned[p] {
                continue;
            }
            assigned[p] = true;
            planets.push((p, Vec::new()));
        }
        for (p, moons) in &mut planets {
            let mut leaves: Vec<usize> = neighbors[*p]
                .iter()
                .map(|&m| m as usize)
                .filter(|&m| !assigned[m] && nodes[m].degree() <= 2)
                .collect();
            leaves.sort_by(|&a, &b| nodes[a].rel.cmp(&nodes[b].rel));
            for m in leaves.into_iter().take(2) {
                if !assigned[m] {
                    assigned[m] = true;
                    moons.push(m);
                }
            }
        }
        protos.push(ProtoSystem {
            sun_idx: sun,
            planets,
        });
    }

    let mut folder_groups: FxHashMap<&str, Vec<usize>> = FxHashMap::default();
    for &idx in hub_order {
        if !assigned[idx] {
            let fk = folder_key(&nodes[idx].rel);
            folder_groups.entry(fk).or_default().push(idx);
        }
    }
    let mut folder_keys: Vec<(&str, Vec<usize>)> = folder_groups
        .into_iter()
        .filter(|(_, members)| members.len() >= 3)
        .collect();
    folder_keys.sort_by(|a, b| a.0.cmp(b.0));

    for (_fk, members) in folder_keys {
        let mut iter = members.into_iter().peekable();
        let mut sun_opt = None;
        for m in iter.by_ref() {
            if !assigned[m] {
                sun_opt = Some(m);
                break;
            }
        }
        let Some(sun) = sun_opt else {
            continue;
        };
        assigned[sun] = true;
        let mut planets = Vec::new();
        for p in iter {
            if planets.len() >= 10 {
                break;
            }
            if !assigned[p] {
                assigned[p] = true;
                planets.push((p, Vec::new()));
            }
        }
        if !planets.is_empty() {
            protos.push(ProtoSystem {
                sun_idx: sun,
                planets,
            });
        }
    }

    let sys_count = protos.len();
    let golden_angle = 2.399_963_2_f32;
    let mut systems = Vec::with_capacity(sys_count);

    for (sys_id, proto) in protos.into_iter().enumerate() {
        let sun = proto.sun_idx;
        let h = hashes[sun];
        let frac = if sys_count <= 1 {
            0.35
        } else {
            (sys_id as f32 + 0.5) / (sys_count as f32)
        };
        let base_r = if sys_count <= 4 { 1.45 } else { 2.05 };
        let radial_span = if sys_count <= 4 {
            0.85
        } else {
            2.8 + 0.032 * (sys_count as f32).min(180.0)
        };
        let sys_radius = base_r + frac.sqrt() * radial_span + signed_f32(h) * 0.14;
        let sys_angle = wrap_angle((sys_id as f32) * golden_angle + signed_f32(mix64(h)) * 0.22);
        let sys_height = signed_f32(mix64(h ^ 0x55aa_55aa)) * (0.28 + 0.14 * (1.0 - frac));
        let sys_speed = 0.14 / (sys_radius.powf(0.85) + 0.45);
        let tilt = signed_f32(mix64(h ^ 0x9988_7766)) * 0.28;
        let s_col = sun_color(h);

        let sun_phase = nodes[sun].phase;
        nodes[sun].body_kind = BodyKind::Sun;
        nodes[sun].system_id = Some(sys_id);
        nodes[sun].sys_radius = sys_radius;
        nodes[sun].sys_angle = sys_angle;
        nodes[sun].sys_height = sys_height;
        nodes[sun].sys_speed = sys_speed;
        nodes[sun].local_radius = 0.0;
        nodes[sun].local_angle = 0.0;
        nodes[sun].local_speed = 0.0;
        nodes[sun].local_tilt = tilt;
        nodes[sun].moon_parent_local_radius = 0.0;
        nodes[sun].moon_parent_local_angle = 0.0;
        nodes[sun].moon_parent_local_speed = 0.0;
        nodes[sun].has_ring = false;
        nodes[sun].solar_size = (0.082 + 0.032 * ((nodes[sun].degree() as f32).ln_1p() / 3.8).min(1.0))
            .clamp(0.082, 0.125);
        nodes[sun].solar_color = s_col;

        let mut orbit_radii = Vec::with_capacity(proto.planets.len());
        for (slot, (p_idx, moons)) in proto.planets.into_iter().enumerate() {
            let ph = hashes[p_idx];
            let p_radius = 0.34 + (slot as f32) * 0.17;
            let p_angle = wrap_angle((slot as f32) * golden_angle + unit_f32(ph) * TAU * 0.35);
            let p_speed = 0.88 / (p_radius.powf(1.35) + 0.15);
            let ringed = slot >= 1 && (slot == 2 || ph.is_multiple_of(4));
            let p_col = planet_color(ph);
            orbit_radii.push(p_radius);

            nodes[p_idx].body_kind = BodyKind::Planet;
            nodes[p_idx].system_id = Some(sys_id);
            nodes[p_idx].sys_radius = sys_radius;
            nodes[p_idx].sys_angle = sys_angle;
            nodes[p_idx].sys_height = sys_height;
            nodes[p_idx].sys_speed = sys_speed;
            nodes[p_idx].phase = sun_phase;
            nodes[p_idx].local_radius = p_radius;
            nodes[p_idx].local_angle = p_angle;
            nodes[p_idx].local_speed = p_speed;
            nodes[p_idx].local_tilt = tilt;
            nodes[p_idx].moon_parent_local_radius = 0.0;
            nodes[p_idx].moon_parent_local_angle = 0.0;
            nodes[p_idx].moon_parent_local_speed = 0.0;
            nodes[p_idx].has_ring = ringed;
            nodes[p_idx].solar_size = if ringed {
                0.068 + 0.012 * unit_f32(ph)
            } else {
                0.044 + 0.016 * unit_f32(ph)
            };
            nodes[p_idx].solar_color = p_col;

            for (m_slot, m_idx) in moons.into_iter().enumerate() {
                let mh = hashes[m_idx];
                let m_radius = 0.13 + (m_slot as f32) * 0.055;
                let m_angle = wrap_angle((m_slot as f32) * PI + unit_f32(mh) * TAU);
                let m_speed = 2.6 - (m_slot as f32) * 0.55;

                nodes[m_idx].body_kind = BodyKind::Moon;
                nodes[m_idx].system_id = Some(sys_id);
                nodes[m_idx].sys_radius = sys_radius;
                nodes[m_idx].sys_angle = sys_angle;
                nodes[m_idx].sys_height = sys_height;
                nodes[m_idx].sys_speed = sys_speed;
                nodes[m_idx].phase = sun_phase;
                nodes[m_idx].local_radius = m_radius;
                nodes[m_idx].local_angle = m_angle;
                nodes[m_idx].local_speed = m_speed;
                nodes[m_idx].local_tilt = tilt;
                nodes[m_idx].moon_parent_local_radius = p_radius;
                nodes[m_idx].moon_parent_local_angle = p_angle;
                nodes[m_idx].moon_parent_local_speed = p_speed;
                nodes[m_idx].has_ring = false;
                nodes[m_idx].solar_size = 0.025 + 0.008 * unit_f32(mh);
                nodes[m_idx].solar_color = [0.84, 0.89, 0.98];
            }
        }

        systems.push(SolarSystem {
            sun_idx: sun,
            sys_radius,
            sys_angle,
            sys_height,
            sys_speed,
            sys_phase: sun_phase,
            tilt,
            orbit_radii,
            color: s_col,
        });
    }

    for (idx, node) in nodes.iter_mut().enumerate() {
        if !assigned[idx] {
            let h = hashes[idx];
            let halo_r = (node.radius * 1.45).max(OUTER_ORBIT_RADIUS * 0.95) + unit_f32(h) * 1.6;
            node.body_kind = BodyKind::RogueStar;
            node.system_id = None;
            node.sys_radius = halo_r;
            node.sys_angle = node.base_angle;
            node.sys_height = node.height * 1.6 + signed_f32(mix64(h)) * 0.35;
            node.sys_speed = 0.09 / (halo_r.powf(0.85) + 0.45);
            node.local_radius = 0.0;
            node.local_angle = 0.0;
            node.local_speed = 0.0;
            node.local_tilt = 0.0;
            node.moon_parent_local_radius = 0.0;
            node.moon_parent_local_angle = 0.0;
            node.moon_parent_local_speed = 0.0;
            node.has_ring = false;
            node.solar_size = 0.026 + 0.010 * unit_f32(mix64(h));
            node.solar_color = [0.70, 0.78, 0.95];
        }
    }

    systems
}

struct BuildReq {
    index: Arc<RwLock<Index>>,
    waker: Arc<dyn Waker>,
}

#[derive(Default)]
pub struct GalaxyBuilder {
    tx: Option<Sender<BuildReq>>,
    rx: Option<Receiver<Arc<GalaxyGraph>>>,
    thread: Option<JoinHandle<()>>,
    pub in_flight: bool,
    pub requested_gen: Option<u64>,
    pub latest: Option<Arc<GalaxyGraph>>,
}

impl Drop for GalaxyBuilder {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

impl GalaxyBuilder {
    fn ensure_worker(&mut self) -> bool {
        if self.tx.is_some() {
            return true;
        }
        let (req_tx, req_rx) = unbounded::<BuildReq>();
        let (res_tx, res_rx) = unbounded::<Arc<GalaxyGraph>>();
        match std::thread::Builder::new()
            .name("iron-sheets-galaxy".into())
            .spawn(move || {
                while let Ok(mut req) = req_rx.recv() {
                    while let Ok(newer) = req_rx.try_recv() {
                        req = newer;
                    }
                    let graph = {
                        let ix = req.index.read();
                        Arc::new(build_galaxy(&ix))
                    };
                    if res_tx.send(graph).is_err() {
                        break;
                    }
                    req.waker.wake();
                }
            }) {
            Ok(h) => {
                self.tx = Some(req_tx);
                self.rx = Some(res_rx);
                self.thread = Some(h);
                true
            }
            Err(_) => false,
        }
    }

    pub fn request(&mut self, index: Arc<RwLock<Index>>, generation: u64, waker: Arc<dyn Waker>) {
        if self.requested_gen == Some(generation) {
            return;
        }
        if !self.ensure_worker() {
            return;
        }
        if let Some(tx) = &self.tx {
            if tx.send(BuildReq { index, waker }).is_ok() {
                self.requested_gen = Some(generation);
                self.in_flight = true;
            }
        }
    }

    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else {
            return false;
        };
        let mut updated = false;
        while let Ok(g) = rx.try_recv() {
            self.latest = Some(g);
            self.in_flight = false;
            updated = true;
        }
        updated
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera3D {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
    pub fov_y: f32,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            yaw: 0.45,
            pitch: 0.52,
            distance: 6.2,
            target: [0.0, 0.0, 0.0],
            fov_y: 48.0f32.to_radians(),
        }
    }
}

impl Camera3D {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw = wrap_angle(self.yaw - dx * 0.0075);
        self.pitch = (self.pitch + dy * 0.0075).clamp(-1.35, 1.35);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        let (right, up) = self.right_up_vectors();
        let scale = self.distance * 0.0018;
        for k in 0..3 {
            self.target[k] = (self.target[k] - right[k] * dx * scale + up[k] * dy * scale)
                .clamp(-14.0, 14.0);
        }
    }

    pub fn zoom(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.distance = (self.distance * factor).clamp(1.2, 28.0);
        }
    }

    pub fn eye_pos(&self) -> [f32; 3] {
        let cp = self.pitch.cos();
        [
            self.target[0] + self.distance * cp * self.yaw.sin(),
            self.target[1] + self.distance * self.pitch.sin(),
            self.target[2] + self.distance * cp * self.yaw.cos(),
        ]
    }

    pub fn right_up_vectors(&self) -> ([f32; 3], [f32; 3]) {
        let eye = self.eye_pos();
        let fwd = normalize3(sub3(self.target, eye));
        let world_up = [0.0, 1.0, 0.0];
        let right = normalize3(cross3(fwd, world_up));
        let up = cross3(right, fwd);
        (right, up)
    }

    pub fn view_matrix(&self) -> [f32; 16] {
        let eye = self.eye_pos();
        let f = normalize3(sub3(self.target, eye));
        let s = normalize3(cross3(f, [0.0, 1.0, 0.0]));
        let u = cross3(s, f);
        [
            s[0],
            u[0],
            -f[0],
            0.0,
            s[1],
            u[1],
            -f[1],
            0.0,
            s[2],
            u[2],
            -f[2],
            0.0,
            -dot3(s, eye),
            -dot3(u, eye),
            dot3(f, eye),
            1.0,
        ]
    }

    pub fn proj_matrix(&self, aspect: f32) -> [f32; 16] {
        let aspect = if aspect.is_finite() && aspect > 0.01 {
            aspect
        } else {
            1.0
        };
        let near = 0.08f32;
        let far = 100.0f32;
        let f = 1.0 / (self.fov_y * 0.5).tan();
        let nf = 1.0 / (near - far);
        [
            f / aspect,
            0.0,
            0.0,
            0.0,
            0.0,
            f,
            0.0,
            0.0,
            0.0,
            0.0,
            (far + near) * nf,
            -1.0,
            0.0,
            0.0,
            (2.0 * far * near) * nf,
            0.0,
        ]
    }

    pub fn view_proj(&self, aspect: f32) -> [f32; 16] {
        mul_mat4(self.proj_matrix(aspect), self.view_matrix())
    }

    pub fn inv_view_proj(&self, aspect: f32) -> [f32; 16] {
        invert_mat4(self.view_proj(aspect)).unwrap_or(IDENTITY_MAT4)
    }

    pub fn project(&self, p: [f32; 3], aspect: f32, width: f32, height: f32) -> Option<([f32; 2], f32)> {
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let vp = self.view_proj(aspect);
        let cx = vp[0] * p[0] + vp[4] * p[1] + vp[8] * p[2] + vp[12];
        let cy = vp[1] * p[0] + vp[5] * p[1] + vp[9] * p[2] + vp[13];
        let cz = vp[2] * p[0] + vp[6] * p[1] + vp[10] * p[2] + vp[14];
        let cw = vp[3] * p[0] + vp[7] * p[1] + vp[11] * p[2] + vp[15];
        if cw <= 0.001 {
            return None;
        }
        let inv_w = 1.0 / cw;
        let ndc_x = cx * inv_w;
        let ndc_y = cy * inv_w;
        let ndc_z = cz * inv_w;
        if !(-1.0..=1.0).contains(&ndc_z) {
            return None;
        }
        let sx = (ndc_x * 0.5 + 0.5) * width;
        let sy = (0.5 - ndc_y * 0.5) * height;
        Some(([sx, sy], ndc_z))
    }

    pub fn occluded_by_black_hole(eye: [f32; 3], p: [f32; 3]) -> bool {
        let d = sub3(p, eye);
        let len_sq = dot3(d, d);
        if len_sq <= 1e-8 {
            return false;
        }
        let t = (-dot3(eye, d) / len_sq).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            return false;
        }
        let closest = [eye[0] + d[0] * t, eye[1] + d[1] * t, eye[2] + d[2] * t];
        let r_occ = BLACK_HOLE_RADIUS * 0.98;
        dot3(closest, closest) < r_occ * r_occ
    }

    #[allow(clippy::too_many_arguments)]
    pub fn pick_star(
        &self,
        graph: &GalaxyGraph,
        time: f32,
        solar_mix: f32,
        aspect: f32,
        viewport: [f32; 2],
        pointer: [f32; 2],
        pick_radius_px: f32,
    ) -> Option<usize> {
        let [width, height] = viewport;
        let eye = self.eye_pos();
        let max_d2 = pick_radius_px * pick_radius_px;
        let mut best: Option<(usize, f32, f32)> = None;
        for (idx, node) in graph.nodes.iter().enumerate() {
            let world = node.position_blended(time, solar_mix);
            if Self::occluded_by_black_hole(eye, world) {
                continue;
            }
            let Some(([sx, sy], z)) = self.project(world, aspect, width, height) else {
                continue;
            };
            let dx = sx - pointer[0];
            let dy = sy - pointer[1];
            let d2 = dx * dx + dy * dy;
            if d2 <= max_d2 {
                let better = match best {
                    None => true,
                    Some((_, bz, bd2)) => z < bz - 0.002 || ((z - bz).abs() <= 0.002 && d2 < bd2),
                };
                if better {
                    best = Some((idx, z, d2));
                }
            }
        }
        best.map(|(idx, _, _)| idx)
    }
}

const IDENTITY_MAT4: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let l = dot3(v, v).sqrt();
    if l > 1e-6 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn mul_mat4(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = a[row] * b[col * 4]
                + a[4 + row] * b[col * 4 + 1]
                + a[8 + row] * b[col * 4 + 2]
                + a[12 + row] * b[col * 4 + 3];
        }
    }
    out
}

fn invert_mat4(m: [f32; 16]) -> Option<[f32; 16]> {
    let mut inv = [0.0f32; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15]
        + m[9] * m[7] * m[14]
        + m[13] * m[6] * m[11]
        - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15]
        - m[8] * m[7] * m[14]
        - m[12] * m[6] * m[11]
        + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15]
        + m[8] * m[7] * m[13]
        + m[12] * m[5] * m[11]
        - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14]
        - m[8] * m[6] * m[13]
        - m[12] * m[5] * m[10]
        + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15]
        - m[9] * m[3] * m[14]
        - m[13] * m[2] * m[11]
        + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15]
        + m[8] * m[3] * m[14]
        + m[12] * m[2] * m[11]
        - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15]
        - m[8] * m[3] * m[13]
        - m[12] * m[1] * m[11]
        + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14]
        + m[8] * m[2] * m[13]
        + m[12] * m[1] * m[10]
        - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15]
        + m[5] * m[3] * m[14]
        + m[13] * m[2] * m[7]
        - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15]
        - m[4] * m[3] * m[14]
        - m[12] * m[2] * m[7]
        + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15]
        + m[4] * m[3] * m[13]
        + m[12] * m[1] * m[7]
        - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14]
        - m[4] * m[2] * m[13]
        - m[12] * m[1] * m[6]
        + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11]
        - m[5] * m[3] * m[10]
        - m[9] * m[2] * m[7]
        + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11]
        + m[4] * m[3] * m[10]
        + m[8] * m[2] * m[7]
        - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11]
        - m[4] * m[3] * m[9]
        - m[8] * m[1] * m[7]
        + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10]
        + m[4] * m[2] * m[9]
        + m[8] * m[1] * m[6]
        - m[8] * m[2] * m[5];

    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    if !det.is_finite() || det.abs() < 1e-8 {
        return None;
    }
    let inv_det = 1.0 / det;
    for v in &mut inv {
        *v *= inv_det;
    }
    Some(inv)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{NoopWaker, state_with};
    use std::time::{Duration, Instant};

    #[test]
    fn empty_index_builds_empty_galaxy() {
        let ix = Index::new();
        let g = build_galaxy(&ix);
        assert!(g.nodes.is_empty() && g.edges.is_empty() && g.hub_order.is_empty());
    }

    #[test]
    fn linked_notes_resolve_edges_and_exclude_self_and_duplicate_links() {
        let (_dir, st) = state_with(&[
            (
                "Hub.md",
                "# Hub\n\n[[A]] [[A]] [[B]] [[Hub]]\n",
            ),
            ("A.md", "# A\n\n[[Hub]] [[B]]\n"),
            ("B.md", "# B\n\n[[Hub]]\n"),
            ("Orphan1.md", "# Orphan 1\n\nNo links.\n"),
            ("Orphan2.md", "# Orphan 2\n\nAlso alone.\n"),
            ("Orphan3.md", "# Orphan 3\n\nLonely.\n"),
        ]);
        let ix = st.indexer.index();
        let ix = ix.read();
        let g = build_galaxy(&ix);
        assert_eq!(g.nodes.len(), 6);
        assert_eq!(g.edges.len(), 3);
        let hub = g.nodes.iter().position(|n| n.rel == "Hub.md").unwrap();
        assert_eq!(g.hub_order[0], hub);
        assert_eq!(g.nodes[hub].out_links, 3);
        assert_eq!(g.nodes[hub].in_links, 2);
        assert_eq!(g.neighbors[hub].len(), 2);

        for n in &g.nodes {
            assert!(
                n.radius >= INNER_ORBIT_RADIUS && n.radius <= OUTER_ORBIT_RADIUS,
                "radius {} out of bounds for {}",
                n.radius,
                n.rel
            );
            assert!(n.radius > BLACK_HOLE_RADIUS * 2.0);
        }
        let orphan_avg: f32 = g
            .nodes
            .iter()
            .filter(|n| n.degree() == 0)
            .map(|n| n.radius)
            .sum::<f32>()
            / 3.0;
        assert!(
            g.nodes[hub].radius < orphan_avg,
            "hub {} should orbit closer than orphans {}",
            g.nodes[hub].radius,
            orphan_avg
        );
    }

    #[test]
    fn differential_orbital_motion_moves_inner_stars_faster() {
        let (_dir, st) = state_with(&[
            ("Core.md", "# Core\n\n[[Mid]] [[Outer]]\n"),
            ("Mid.md", "# Mid\n\n[[Core]]\n"),
            ("Outer.md", "# Outer\n\nAlone.\n"),
        ]);
        let g = build_galaxy(&st.indexer.index().read());
        let core = g.nodes.iter().find(|n| n.rel == "Core.md").unwrap();
        let outer = g.nodes.iter().find(|n| n.rel == "Outer.md").unwrap();
        assert!(core.angular_speed > outer.angular_speed);
        let p0 = core.position(0.0);
        let p1 = core.position(1.0);
        let r0 = (p0[0] * p0[0] + p0[2] * p0[2]).sqrt();
        let r1 = (p1[0] * p1[0] + p1[2] * p1[2]).sqrt();
        assert!((r0 - core.radius).abs() < 1e-4 && (r1 - core.radius).abs() < 1e-4);
        assert!((p0[0] - p1[0]).abs() > 0.01);
    }

    #[test]
    fn camera_projection_picking_and_black_hole_occlusion() {
        let (_dir, st) = state_with(&[
            ("Alpha.md", "# Alpha\n\n[[Beta]]\n"),
            ("Beta.md", "# Beta\n\n[[Alpha]]\n"),
        ]);
        let mut g = build_galaxy(&st.indexer.index().read());
        g.nodes[0].radius = 1.2;
        g.nodes[0].base_angle = 0.0;
        g.nodes[0].height = 0.0;
        g.nodes[0].phase = 0.0;

        let cam = Camera3D {
            yaw: 0.0,
            pitch: 0.0,
            distance: 5.0,
            ..Default::default()
        };
        let aspect = 16.0 / 9.0;
        let (w, h) = (1280.0, 720.0);

        let eye = cam.eye_pos();
        assert!(!Camera3D::occluded_by_black_hole(eye, [0.0, 0.0, 1.2]));
        assert!(Camera3D::occluded_by_black_hole(eye, [0.0, 0.0, -1.2]));

        let p = g.nodes[0].position(0.0);
        let (screen, _) = cam.project(p, aspect, w, h).expect("visible star");
        assert_eq!(cam.pick_star(&g, 0.0, 0.0, aspect, [w, h], screen, 12.0), Some(0));

        g.nodes[0].base_angle = -PI * 0.5;
        let behind = g.nodes[0].position(0.0);
        assert!(Camera3D::occluded_by_black_hole(eye, behind));
        let (sb, _) = cam.project(behind, aspect, w, h).expect("projects behind BH");
        assert_eq!(cam.pick_star(&g, 0.0, 0.0, aspect, [w, h], sb, 20.0), None);

        let vp = cam.view_proj(aspect);
        let inv = cam.inv_view_proj(aspect);
        let prod = mul_mat4(vp, inv);
        for r in 0..4 {
            for c in 0..4 {
                let want = if r == c { 1.0 } else { 0.0 };
                assert!((prod[c * 4 + r] - want).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn background_builder_runs_off_thread_and_delivers_graph() {
        let (_dir, st) = state_with(&[("A.md", "[[B]]\n"), ("B.md", "[[A]]\n")]);
        let mut builder = GalaxyBuilder::default();
        let waker: Arc<dyn Waker> = Arc::new(NoopWaker);
        let index_gen = st.indexer.index().read().generation();
        builder.request(st.indexer.index(), index_gen, waker);
        assert!(builder.in_flight);
        let t0 = Instant::now();
        while !builder.poll() {
            assert!(t0.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!builder.in_flight);
        let g = builder.latest.as_ref().unwrap();
        assert_eq!((g.nodes.len(), g.edges.len()), (2, 1));
    }

    #[test]
    fn build_galaxy_handles_2000_notes_and_6000_links_quickly() {
        let mut files = Vec::with_capacity(2000);
        for i in 0..2000usize {
            let a = (i + 1) % 2000;
            let b = (i + 7) % 2000;
            let c = (i * 31 + 13) % 2000;
            files.push((
                format!("f{:02}/Note_{i:04}.md", i % 24),
                format!("# Note {i}\n\n[[Note_{a:04}]] [[Note_{b:04}]] [[Note_{c:04}]]\n"),
            ));
        }
        let refs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
        let (_dir, st) = state_with(&refs);
        let ix = st.indexer.index();
        let ix = ix.read();
        let t0 = Instant::now();
        let g = build_galaxy(&ix);
        let elapsed = t0.elapsed();
        assert_eq!(g.nodes.len(), 2000);
        assert!(g.edges.len() >= 5000);
        assert!(
            elapsed < Duration::from_secs(2),
            "unexpectedly slow: {elapsed:?}"
        );
    }

    #[test]
    fn solar_systems_group_link_and_folder_clusters_cleanly() {
        let (_dir, st) = state_with(&[
            ("Hub.md", "# Hub\n\n[[P1]] [[P2]] [[P3]]\n"),
            ("P1.md", "# P1\n\n[[M1]] [[M2]]\n"),
            ("P2.md", "# P2\n\nBody.\n"),
            ("P3.md", "# P3\n\nBody.\n"),
            ("M1.md", "# M1\n\nLeaf.\n"),
            ("M2.md", "# M2\n\nLeaf.\n"),
            ("notes/A.md", "# A\n\nAlone.\n"),
            ("notes/B.md", "# B\n\nAlone.\n"),
            ("notes/C.md", "# C\n\nAlone.\n"),
            ("Stray.md", "# Stray\n\nLonely.\n"),
        ]);
        let g = build_galaxy(&st.indexer.index().read());
        assert!(g.solar_systems.len() >= 2);
        let hub = g.nodes.iter().find(|n| n.rel == "Hub.md").unwrap();
        let p1 = g.nodes.iter().find(|n| n.rel == "P1.md").unwrap();
        let m1 = g.nodes.iter().find(|n| n.rel == "M1.md").unwrap();
        let stray = g.nodes.iter().find(|n| n.rel == "Stray.md").unwrap();
        assert_eq!(hub.body_kind, BodyKind::Sun);
        assert_eq!(p1.body_kind, BodyKind::Planet);
        assert_eq!(m1.body_kind, BodyKind::Moon);
        assert_eq!(stray.body_kind, BodyKind::RogueStar);
        assert_eq!(hub.system_id, p1.system_id);
        assert_eq!(hub.system_id, m1.system_id);

        for n in &g.nodes {
            let g0 = n.position(1.25);
            let s1 = n.solar_position(1.25);
            let b0 = n.position_blended(1.25, 0.0);
            let b1 = n.position_blended(1.25, 1.0);
            let bh = n.position_blended(1.25, 0.5);
            assert_eq!(g0, b0);
            assert_eq!(s1, b1);
            assert!(bh.iter().all(|v| v.is_finite()));
        }
    }
}
