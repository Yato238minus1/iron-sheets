#[derive(Debug, Default, Clone, Copy)]
pub struct ImeFilter {
    composing: bool,
}

impl ImeFilter {
    pub fn filter(&mut self, events: &mut Vec<egui::Event>) {
        if !events.iter().any(|e| matches!(e, egui::Event::Ime(_))) {
            return;
        }
        events.retain(|e| match e {
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) if text.is_empty() => {
                let keep = self.composing;
                self.composing = false;
                keep
            }
            egui::Event::Ime(egui::ImeEvent::Preedit { .. }) => {
                self.composing = true;
                true
            }
            egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                self.composing = false;
                true
            }
            _ => true,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, ImeEvent};

    fn pre(t: &str) -> Event {
        Event::Ime(ImeEvent::Preedit {
            text: t.into(),
            active_range_chars: None,
        })
    }

    #[test]
    fn idle_empty_preedit_is_dropped() {
        let mut f = ImeFilter::default();
        let mut ev = vec![pre("")];
        f.filter(&mut ev);
        assert!(ev.is_empty());
        let mut ev = vec![pre(""), Event::Text("a".into())];
        f.filter(&mut ev);
        assert_eq!(ev, vec![Event::Text("a".into())]);
    }

    #[test]
    fn composition_keeps_its_events_including_the_clearing_preedit() {
        let mut f = ImeFilter::default();
        let mut ev = vec![pre("ka")];
        f.filter(&mut ev);
        assert_eq!(ev.len(), 1);
        let mut ev = vec![pre("")];
        f.filter(&mut ev);
        assert_eq!(ev, vec![pre("")]);
        let mut ev = vec![pre("")];
        f.filter(&mut ev);
        assert!(ev.is_empty());
    }

    #[test]
    fn commit_ends_the_composition() {
        let mut f = ImeFilter::default();
        let mut ev = vec![
            pre("ka"),
            Event::Ime(ImeEvent::Commit("か".into())),
            pre(""),
        ];
        f.filter(&mut ev);
        assert_eq!(
            ev,
            vec![pre("ka"), Event::Ime(ImeEvent::Commit("か".into()))]
        );
    }
}
