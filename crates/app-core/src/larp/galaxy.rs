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
}

impl GalaxyGraph {
    pub fn empty(generation: u64) -> Self {
        Self {
            generation,
            nodes: Vec::new(),
            edges: Vec::new(),
            hub_order: Vec::new(),
            neighbors: Vec::new(),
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
        });
    }

    GalaxyGraph {
        generation,
        nodes,
        edges,
        hub_order,
        neighbors,
    }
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
                .clamp(-8.0, 8.0);
        }
    }

    pub fn zoom(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.distance = (self.distance * factor).clamp(1.2, 20.0);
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

    pub fn pick_star(
        &self,
        graph: &GalaxyGraph,
        time: f32,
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
            let world = node.position(time);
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
        assert_eq!(cam.pick_star(&g, 0.0, aspect, [w, h], screen, 12.0), Some(0));

        g.nodes[0].base_angle = -PI * 0.5;
        let behind = g.nodes[0].position(0.0);
        assert!(Camera3D::occluded_by_black_hole(eye, behind));
        let (sb, _) = cam.project(behind, aspect, w, h).expect("projects behind BH");
        assert_eq!(cam.pick_star(&g, 0.0, aspect, [w, h], sb, 20.0), None);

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
}
