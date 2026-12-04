//! Stale-while-revalidate cache (report section 3.4).
//!
//! `peek` = render path: whatever is stored is shown on the first frame.
//! Freshness (TTL) only drives the badge; it never blocks rendering.
//! `put` = the silent swap after a background revalidation succeeds.
//!
//! Hit/miss counters are mount-scoped (recorded via `record`), because in
//! immediate mode the render path runs every frame and would inflate them.

use std::collections::HashMap;

use crate::demo_data::{generate_feed, Post};

pub struct Entry {
    pub gen: usize,
    pub fetched_at: f64,
    pub feed: Vec<Post>,
}

pub struct SwrCache {
    pub ttl_s: f32,
    map: HashMap<&'static str, Entry>,
    pub hits: u32,
    pub misses: u32,
    pub revalidations: u32,
}

impl SwrCache {
    pub fn new() -> Self {
        Self {
            ttl_s: 8.0,
            map: HashMap::new(),
            hits: 0,
            misses: 0,
            revalidations: 0,
        }
    }

    /// Render-path read without side effects: safe to call every frame.
    pub fn peek(&self, key: &'static str) -> Option<&Entry> {
        self.map.get(key)
    }

    pub fn has(&self, key: &'static str) -> bool {
        self.map.contains_key(key)
    }

    /// Count one mount decision (hit = rendered from cache, fresh or stale).
    pub fn record(&mut self, hit: bool) {
        if hit {
            self.hits += 1;
        } else {
            self.misses += 1;
        }
    }

    /// Silent swap: replaces the entry and returns the generation it replaced.
    pub fn put(&mut self, key: &'static str, gen: usize, fetched_at: f64) -> usize {
        self.revalidations += 1;
        let old_gen = self.map.get(key).map(|e| e.gen).unwrap_or(gen);
        self.map.insert(
            key,
            Entry {
                gen,
                fetched_at,
                feed: generate_feed(0xBE_EF, gen),
            },
        );
        old_gen
    }

    pub fn is_stale(&self, key: &'static str, now: f64) -> bool {
        match self.map.get(key) {
            Some(e) => now - e.fetched_at > self.ttl_s as f64,
            None => false,
        }
    }

    pub fn hit_ratio(&self) -> f32 {
        let total = self.hits + self.misses;
        if total == 0 {
            0.0
        } else {
            self.hits as f32 / total as f32 * 100.0
        }
    }
}
