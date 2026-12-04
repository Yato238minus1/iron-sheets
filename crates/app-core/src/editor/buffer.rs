use super::transaction::Edit;

const REBUILD_ABOVE: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    starts: Vec<u32>,
}

impl LineIndex {
    pub fn new(text: &str) -> LineIndex {
        let starts = std::iter::once(0)
            .chain(memchr::memchr_iter(b'\n', text.as_bytes()).map(|i| i as u32 + 1))
            .collect();
        LineIndex { starts }
    }

    pub fn lines(&self) -> usize {
        self.starts.len()
    }

    pub fn line_of(&self, byte: usize) -> usize {
        self.starts
            .partition_point(|&s| s as usize <= byte)
            .saturating_sub(1)
    }

    pub fn start_of(&self, line: usize) -> usize {
        self.starts[line.min(self.starts.len() - 1)] as usize
    }

    pub(crate) fn apply(&mut self, edits: &[Edit], new_text: &str) {
        if edits.len() > REBUILD_ABOVE {
            *self = LineIndex::new(new_text);
            return;
        }
        for e in edits.iter().rev() {
            let lo = self
                .starts
                .partition_point(|&s| s as usize <= e.range.start);
            let hi = self.starts.partition_point(|&s| s as usize <= e.range.end);
            let added = e.insert.matches('\n').count();
            let at = e.range.start;
            self.starts.splice(
                lo..hi,
                e.insert
                    .match_indices('\n')
                    .map(|(i, _)| (at + i + 1) as u32),
            );
            let delta = e.insert.len() as isize - e.range.len() as isize;
            if delta != 0 {
                for s in &mut self.starts[lo + added..] {
                    *s = (*s as isize + delta) as u32;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn line_starts() {
        assert_eq!(super::LineIndex::new("").starts, [0]);
        assert_eq!(super::LineIndex::new("a\n\nbé\n").starts, [0, 2, 3, 7]);
    }
}
