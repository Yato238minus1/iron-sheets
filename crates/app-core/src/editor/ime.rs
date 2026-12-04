use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Composition {
    pub at: usize,
    pub text: String,
    pub cursor: Option<Range<usize>>,
}

impl Composition {
    pub fn preedit(
        slot: &mut Option<Composition>,
        caret: usize,
        text: &str,
        active: Option<Range<usize>>,
    ) {
        if text.is_empty() {
            *slot = None;
            return;
        }
        let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(b, _)| b);
        let cursor = active.map(|r| byte(r.start)..byte(r.end));
        let at = slot.as_ref().map_or(caret, |c| c.at);
        *slot = Some(Composition {
            at,
            text: text.to_owned(),
            cursor,
        });
    }

    pub fn caret_in_text(&self) -> usize {
        self.cursor.as_ref().map_or(self.text.len(), |c| c.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preedit_starts_updates_and_clears() {
        let mut c = None;
        Composition::preedit(&mut c, 5, "に", Some(0..1));
        assert_eq!(
            c,
            Some(Composition {
                at: 5,
                text: "に".into(),
                cursor: Some(0..3)
            })
        );
        Composition::preedit(&mut c, 9, "にほ", None);
        assert_eq!(c.as_ref().map(|c| (c.at, c.caret_in_text())), Some((5, 6)));
        Composition::preedit(&mut c, 9, "", None);
        assert_eq!(c, None, "an empty preedit while composing clears it");
        Composition::preedit(&mut c, 9, "", None);
        assert_eq!(c, None, "and outside a composition it is nothing");
    }

    #[test]
    fn active_range_is_converted_from_chars_to_bytes() {
        let mut c = None;
        Composition::preedit(&mut c, 0, "aé字b", Some(1..3));
        assert_eq!(c.expect("composing").cursor, Some(1..6));
        let mut c = None;
        Composition::preedit(&mut c, 0, "ab", Some(1..9));
        assert_eq!(
            c.expect("composing").cursor,
            Some(1..2),
            "clamped to the text"
        );
    }
}
