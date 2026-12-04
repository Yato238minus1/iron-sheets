//! Deterministic demo data. Every "fetch generation" produces slightly
//! different content (likes drift upward), so a stale-while-revalidate swap
//! or a prefetch hit is visible to the eye.

pub struct Post {
    pub id: u32,
    pub author: String,
    pub body: String,
    pub likes: u32,
    pub hue: f32,
}

const AUTHORS: [&str; 8] = [
    "Maya K.", "Tom R.", "Ines P.", "Jules A.", "Sofia L.", "Ravi N.",
    "Nora B.", "Erik S.",
];

const BODIES: [&str; 8] = [
    "Morning loop on the ridge trail - 12.4 km, 640 m gain.",
    "Shipped the skeleton screen refactor. Frames feel calmer already.",
    "The offline queue survived the subway. Zero lost notes.",
    "Prefetching on hover intent: the detail page now opens before it loads.",
    "Cache-first reads made the profile instant on second visits.",
    "Rolled back an optimistic like today. The toast saved the day.",
    "Frame budget review: 8.3 ms at 120 Hz is a hard but honest teacher.",
    "Warm start cut TTA from 1.9 s to 0.4 s. That is the whole app, felt.",
];

fn xorshift(mut x: u64) -> u64 {
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    x
}

pub fn generate_feed(seed: u64, gen: usize) -> Vec<Post> {
    let mut x = xorshift(seed ^ (gen as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    (0..7)
        .map(|i| {
            x = xorshift(x);
            let likes = (x % 40) as u32 + 12 + (gen as u32) * 9;
            Post {
                id: (gen as u32) * 100 + i as u32,
                author: AUTHORS[(i % AUTHORS.len()) as usize].to_owned(),
                body: BODIES[((i as usize) + gen) % BODIES.len()].to_owned(),
                likes,
                hue: ((x >> 8) % 360) as f32,
            }
        })
        .collect()
}
