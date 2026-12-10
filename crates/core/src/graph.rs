pub const NO_GROUP: u32 = u32::MAX;
pub const ALPHA_MIN: f32 = 0.002;
const ALPHA_DECAY: f32 = 0.0205;
const MAX_DEPTH: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub repulsion: f32,
    pub link_distance: f32,
    pub gravity: f32,
    pub group_gravity: f32,
    pub theta: f32,
    pub friction: f32,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            repulsion: 60.0,
            link_distance: 40.0,
            gravity: 0.03,
            group_gravity: 0.0,
            theta: 0.8,
            friction: 0.4,
        }
    }
}

#[derive(Clone, Copy)]
struct Cell {
    com: [f32; 2],
    mass: f32,
    width: f32,
    start: u32,
    end: u32,
    kids: [u32; 4],
}

struct Spring {
    a: u32,
    b: u32,
    bias: f32,
    strength: f32,
}

pub struct Layout {
    pub pos: Vec<[f32; 2]>,
    vel: Vec<[f32; 2]>,
    pub pinned: Vec<bool>,
    springs: Vec<Spring>,
    groups: Vec<u32>,
    pub params: Params,
    pub alpha: f32,
    cells: Vec<Cell>,
    order: Vec<u32>,
    force: Vec<[f32; 2]>,
}

pub fn seed_pos(seed: u64, i: usize) -> [f32; 2] {
    let r = 10.0 * (0.5 + i as f32).sqrt();
    let turn = (mix(seed) % 3600) as f32 / 3600.0 * std::f32::consts::TAU;
    let a = i as f32 * std::f32::consts::PI * (3.0 - 5f32.sqrt()) + turn;
    let j = mix(seed ^ (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let jit = |s: u64| ((s & 0xffff) as f32 / 65535.0 - 0.5) * 2.0;
    [r * a.cos() + jit(j), r * a.sin() + jit(j >> 16)]
}

pub fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl Layout {
    pub fn new(
        pos: Vec<[f32; 2]>,
        edges: &[(u32, u32)],
        groups: Vec<u32>,
        params: Params,
    ) -> Layout {
        let n = pos.len();
        let mut deg = vec![0u32; n];
        let edges: Vec<(u32, u32)> = edges
            .iter()
            .copied()
            .filter(|&(a, b)| a != b && (a as usize) < n && (b as usize) < n)
            .collect();
        for &(a, b) in &edges {
            deg[a as usize] += 1;
            deg[b as usize] += 1;
        }
        let springs = edges
            .iter()
            .map(|&(a, b)| {
                let (da, db) = (deg[a as usize] as f32, deg[b as usize] as f32);
                Spring {
                    a,
                    b,
                    bias: da / (da + db),
                    strength: 1.0 / da.min(db),
                }
            })
            .collect();
        let mut groups = groups;
        groups.resize(n, NO_GROUP);
        Layout {
            vel: vec![[0.0; 2]; n],
            pinned: vec![false; n],
            pos,
            springs,
            groups,
            params,
            alpha: 1.0,
            cells: Vec::new(),
            order: Vec::new(),
            force: vec![[0.0; 2]; n],
        }
    }

    pub fn len(&self) -> usize {
        self.pos.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pos.is_empty()
    }

    pub fn settled(&self) -> bool {
        self.alpha < ALPHA_MIN
    }

    pub fn heat(&mut self, alpha: f32) {
        self.alpha = self.alpha.max(alpha);
    }

    pub fn pin(&mut self, i: usize, p: [f32; 2]) {
        if i < self.pos.len() {
            self.pos[i] = p;
            self.vel[i] = [0.0; 2];
            self.pinned[i] = true;
        }
    }

    pub fn unpin(&mut self, i: usize) {
        if let Some(p) = self.pinned.get_mut(i) {
            *p = false;
        }
    }

    pub fn step(&mut self) -> f32 {
        self.alpha += -self.alpha * ALPHA_DECAY;
        self.compute(false);
        let (a, keep) = (self.alpha, 1.0 - self.params.friction);
        let mut energy = 0.0;
        for i in 0..self.pos.len() {
            if self.pinned[i] {
                self.vel[i] = [0.0; 2];
                continue;
            }
            let (v, f) = (&mut self.vel[i], self.force[i]);
            v[0] = (v[0] + f[0] * a) * keep;
            v[1] = (v[1] + f[1] * a) * keep;
            self.pos[i][0] += v[0];
            self.pos[i][1] += v[1];
            energy += v[0] * v[0] + v[1] * v[1];
        }
        energy
    }

    #[doc(hidden)]
    pub fn forces(&mut self, exact: bool) -> Vec<[f32; 2]> {
        self.compute(exact);
        self.force.clone()
    }

    fn compute(&mut self, exact: bool) {
        let n = self.pos.len();
        self.force.clear();
        self.force.resize(n, [0.0; 2]);
        if n == 0 {
            return;
        }
        if exact {
            self.repel_exact();
        } else {
            use rayon::prelude::*;
            self.build_tree();
            let me = &*self;
            let f: Vec<[f32; 2]> = (0..n)
                .into_par_iter()
                .with_min_len(256)
                .map_init(Vec::new, |stack, i| me.repel_tree(i, stack))
                .collect();
            self.force = f;
        }
        for s in &self.springs {
            let (a, b) = (self.pos[s.a as usize], self.pos[s.b as usize]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
            let k = (l - self.params.link_distance) / l * s.strength;
            let (kx, ky) = (d[0] * k, d[1] * k);
            let fb = &mut self.force[s.b as usize];
            fb[0] -= kx * s.bias;
            fb[1] -= ky * s.bias;
            let fa = &mut self.force[s.a as usize];
            fa[0] += kx * (1.0 - s.bias);
            fa[1] += ky * (1.0 - s.bias);
        }
        let g = self.params.gravity;
        for (f, p) in self.force.iter_mut().zip(&self.pos) {
            f[0] -= p[0] * g;
            f[1] -= p[1] * g;
        }
        self.group_pull();
    }

    fn group_pull(&mut self) {
        let gg = self.params.group_gravity;
        if gg <= 0.0 {
            return;
        }
        let mut sums: rustc_hash::FxHashMap<u32, ([f32; 2], f32)> = Default::default();
        for (p, &g) in self.pos.iter().zip(&self.groups) {
            if g != NO_GROUP {
                let e = sums.entry(g).or_insert(([0.0; 2], 0.0));
                e.0[0] += p[0];
                e.0[1] += p[1];
                e.1 += 1.0;
            }
        }
        for ((f, p), g) in self.force.iter_mut().zip(&self.pos).zip(&self.groups) {
            if let Some((s, m)) = sums.get(g).filter(|s| s.1 > 1.0) {
                f[0] += (s[0] / m - p[0]) * gg;
                f[1] += (s[1] / m - p[1]) * gg;
            }
        }
    }

    fn repel_exact(&mut self) {
        let r = self.params.repulsion;
        for i in 0..self.pos.len() {
            let p = self.pos[i];
            let mut f = [0.0f32; 2];
            for (j, q) in self.pos.iter().enumerate() {
                if j != i {
                    add_repulsion(&mut f, p, *q, r);
                }
            }
            self.force[i] = f;
        }
    }

    fn build_tree(&mut self) {
        let n = self.pos.len();
        self.cells.clear();
        self.order.clear();
        self.order.extend(0..n as u32);
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in &self.pos {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.0) * 1.0001;
        self.split(0, n, lo, size, 0);
    }

    fn split(&mut self, start: usize, end: usize, min: [f32; 2], size: f32, depth: u32) -> u32 {
        let id = self.cells.len() as u32;
        let mut c = [0.0f32; 2];
        for &i in &self.order[start..end] {
            let p = self.pos[i as usize];
            c[0] += p[0];
            c[1] += p[1];
        }
        let m = (end - start) as f32;
        self.cells.push(Cell {
            com: [c[0] / m, c[1] / m],
            mass: m,
            width: size,
            start: start as u32,
            end: end as u32,
            kids: [0; 4],
        });
        if end - start <= 1 || depth >= MAX_DEPTH {
            return id;
        }
        let h = size / 2.0;
        let mid = [min[0] + h, min[1] + h];
        let pos = &self.pos;
        let quad = |i: u32| {
            let p = pos[i as usize];
            usize::from(p[0] >= mid[0]) | usize::from(p[1] >= mid[1]) << 1
        };
        self.order[start..end].sort_unstable_by_key(|&i| quad(i));
        let mut ends = [start; 4];
        let mut s = start;
        for (k, e) in ends.iter_mut().enumerate() {
            s += self.order[s..end]
                .iter()
                .take_while(|&&i| quad(i) == k)
                .count();
            *e = s;
        }
        let mut s = start;
        for (k, &e) in ends.iter().enumerate() {
            if e > s {
                let at = [min[0] + h * (k & 1) as f32, min[1] + h * (k >> 1) as f32];
                let kid = self.split(s, e, at, h, depth + 1);
                self.cells[id as usize].kids[k] = kid;
            }
            s = e;
        }
        id
    }

    fn repel_tree(&self, i: usize, stack: &mut Vec<u32>) -> [f32; 2] {
        let (p, r) = (self.pos[i], self.params.repulsion);
        let theta2 = self.params.theta * self.params.theta;
        let mut f = [0.0f32; 2];
        stack.clear();
        stack.push(0);
        while let Some(c) = stack.pop() {
            let cell = self.cells[c as usize];
            let leaf = cell.kids == [0; 4];
            if !leaf {
                let (dx, dy) = (p[0] - cell.com[0], p[1] - cell.com[1]);
                let l2 = dx * dx + dy * dy;
                if cell.width * cell.width < theta2 * l2 {
                    let w = r * cell.mass / l2.max(1.0);
                    f[0] += dx * w;
                    f[1] += dy * w;
                } else {
                    stack.extend(cell.kids.iter().copied().filter(|&k| k != 0));
                }
                continue;
            }
            for &j in &self.order[cell.start as usize..cell.end as usize] {
                if j as usize != i {
                    add_repulsion(&mut f, p, self.pos[j as usize], r);
                }
            }
        }
        f
    }
}

fn add_repulsion(f: &mut [f32; 2], p: [f32; 2], q: [f32; 2], r: f32) {
    let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
    let l2 = dx * dx + dy * dy;
    if l2 > 0.0 {
        let w = r / l2.max(1.0);
        f[0] += dx * w;
        f[1] += dy * w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(n: usize, seed: u64) -> Layout {
        let pos = (0..n).map(|i| seed_pos(seed, i)).collect();
        let edges: Vec<(u32, u32)> = (0..n as u32).map(|i| (i, (i + 1) % n as u32)).collect();
        Layout::new(pos, &edges, Vec::new(), Params::default())
    }

    fn random_graph(n: usize, m: usize, seed: u64) -> Layout {
        let pos = (0..n).map(|i| seed_pos(seed, i)).collect();
        let edges: Vec<(u32, u32)> = (0..m as u64)
            .map(|k| {
                let h = mix(seed ^ k);
                ((h % n as u64) as u32, ((h >> 32) % n as u64) as u32)
            })
            .collect();
        Layout::new(pos, &edges, Vec::new(), Params::default())
    }

    #[test]
    fn energy_falls_and_the_layout_settles() {
        let mut l = random_graph(300, 600, 7);
        let e: Vec<f32> = (0..400).map(|_| l.step()).collect();
        assert!(l.settled(), "alpha {}", l.alpha);
        let avg = |s: &[f32]| s.iter().sum::<f32>() / s.len() as f32;
        let (early, late) = (avg(&e[5..25]), avg(&e[380..400]));
        assert!(late < early * 0.01, "early {early} late {late}");
        let peak = e.iter().copied().fold(0.0, f32::max);
        assert!(e[399] < peak * 1e-3);
        assert!(l.pos.iter().all(|p| p[0].is_finite() && p[1].is_finite()));
    }

    #[test]
    fn barnes_hut_matches_the_naive_sum_on_small_graphs() {
        for (theta, tol) in [(0.8, 0.1), (0.4, 0.02)] {
            for seed in 0..5 {
                let mut l = random_graph(120, 200, seed);
                for _ in 0..30 {
                    l.step();
                }
                l.params.theta = theta;
                let (bh, exact) = (l.forces(false), l.forces(true));
                let (mut err, mut norm) = (0.0f32, 0.0f32);
                for (a, b) in bh.iter().zip(&exact) {
                    err += (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
                    norm += b[0].powi(2) + b[1].powi(2);
                }
                let rel = (err / norm).sqrt();
                assert!(rel < tol, "theta {theta} seed {seed}: {rel}");
            }
        }
        let mut l = ring(5, 1);
        l.params.theta = 0.0;
        let (bh, exact) = (l.forces(false), l.forces(true));
        for (a, b) in bh.iter().zip(&exact) {
            assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3);
        }
    }

    #[test]
    fn same_seed_same_layout_other_seed_other_layout() {
        let run = |seed| {
            let mut l = random_graph(200, 300, seed);
            for _ in 0..100 {
                l.step();
            }
            l.pos
        };
        assert_eq!(run(3), run(3));
        assert_ne!(run(3), run(4));
    }

    #[test]
    fn linked_nodes_end_closer_than_unlinked_ones() {
        let mut l = ring(40, 2);
        while !l.settled() {
            l.step();
        }
        let d = |a: usize, b: usize| {
            let (p, q) = (l.pos[a], l.pos[b]);
            ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()
        };
        let linked = (0..40).map(|i| d(i, (i + 1) % 40)).sum::<f32>() / 40.0;
        let all = (0..40)
            .flat_map(|i| (0..40).map(move |j| (i, j)))
            .map(|(i, j)| d(i, j))
            .sum::<f32>()
            / 1560.0;
        assert!(linked < all / 2.0, "{linked} vs {all}");
    }

    #[test]
    fn pinned_nodes_stay_and_coincident_points_do_not_blow_up() {
        let mut l = Layout::new(
            vec![[5.0, 5.0]; 50],
            &[(0, 1)],
            Vec::new(),
            Params::default(),
        );
        l.pin(3, [100.0, -40.0]);
        for _ in 0..50 {
            l.step();
        }
        assert_eq!(l.pos[3], [100.0, -40.0]);
        assert!(l.pos.iter().all(|p| p[0].is_finite() && p[1].is_finite()));
    }

    #[test]
    fn group_gravity_pulls_a_group_together() {
        let spread = |gg: f32| {
            let pos = (0..60).map(|i| seed_pos(9, i)).collect();
            let groups = (0..60).map(|i| (i % 2) as u32).collect();
            let mut l = Layout::new(
                pos,
                &[],
                groups,
                Params {
                    group_gravity: gg,
                    ..Params::default()
                },
            );
            while !l.settled() {
                l.step();
            }
            let even: Vec<[f32; 2]> = l.pos.iter().step_by(2).copied().collect();
            let c = even
                .iter()
                .fold([0.0, 0.0], |a, p| [a[0] + p[0] / 30.0, a[1] + p[1] / 30.0]);
            even.iter()
                .map(|p| (p[0] - c[0]).hypot(p[1] - c[1]))
                .sum::<f32>()
        };
        assert!(spread(0.3) < spread(0.0) * 0.8);
    }

    #[test]
    #[ignore]
    fn measure_step_5000_nodes_20000_edges() {
        let mut l = random_graph(5000, 20000, 11);
        let t = std::time::Instant::now();
        let mut steps = 0;
        while !l.settled() {
            l.step();
            steps += 1;
        }
        let total = t.elapsed();
        let mut e = random_graph(5000, 20000, 11);
        let t = std::time::Instant::now();
        e.forces(true);
        println!(
            "barnes-hut: {steps} steps to settle in {:.0} ms ({:.2} ms/step); naive forces once {:.1} ms",
            total.as_secs_f64() * 1e3,
            total.as_secs_f64() * 1e3 / steps as f64,
            t.elapsed().as_secs_f64() * 1e3
        );
    }
}
