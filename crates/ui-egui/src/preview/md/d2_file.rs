use super::MarkdownPreview;
use crate::command::Command;
use crate::state::AppState;
use iron_sheets_app_core::i18n::tr;

pub(crate) const MAX_BYTES: usize = 1 << 20;

pub(crate) fn undrawn(text: &str) -> Option<&'static str> {
    if text.len() > MAX_BYTES {
        return Some(tr(
            "Too large to draw as a diagram; Source view shows the file",
        ));
    }
    let empty = text.trim().is_empty();
    empty.then(|| tr("Empty diagram. Write for example: a -> b"))
}

pub(crate) fn fenced(text: &str) -> String {
    let ticks = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(ticks.max(2) + 1);
    let end = if text.ends_with('\n') || text.is_empty() {
        ""
    } else {
        "\n"
    };
    format!("{fence}d2\n{text}{end}{fence}\n")
}

#[cfg(feature = "d2")]
pub(crate) fn note_files(
    note: &std::path::Path,
    index: &std::sync::Arc<parking_lot::RwLock<iron_sheets_core::index::Index>>,
    remote: std::collections::BTreeMap<String, std::path::PathBuf>,
) -> std::sync::Arc<super::d2_files::NoteFiles> {
    std::sync::Arc::new(super::d2_files::NoteFiles::new(&super::mermaid::Context {
        note: note.to_path_buf(),
        index: Some(index.clone()),
        remote,
        ..Default::default()
    }))
}

impl MarkdownPreview {
    pub fn show_d2(&mut self, ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) {
        let Some(tab) = state.tabs.tabs.get(tab_index) else {
            return;
        };
        let (path, tab_id) = (tab.path.clone(), tab.id);
        let Some(doc) = state.docs.get(&path) else {
            super::loading_skeleton(ui, state.config.animations_on(state.system_animations));
            return;
        };
        let version = doc.version;
        let known = self.d2_file.take();
        let known = known.filter(|k| k.0 == path && k.1 == version);
        let md = match known {
            Some((_, _, md)) => md,
            None => match undrawn(&doc.text) {
                Some(why) => {
                    ui.weak(why);
                    return;
                }
                None => fenced(&doc.text),
            },
        };
        let before = state.commands.len();
        let mut scroll = std::mem::take(&mut state.tabs.tabs[tab_index].preview_scroll);
        self.show_doc(
            ui,
            state,
            &path,
            tab_id,
            Some((&md, version)),
            &mut scroll,
            false,
            None,
        );
        self.d2_file = Some((path, version, md));
        if let Some(t) = state.tabs.tabs.get_mut(tab_index) {
            t.preview_scroll = scroll;
        }
        for c in state.commands.iter_mut().skip(before) {
            if let Command::ScrollToLine(l) = c {
                *l = l.saturating_sub(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fenced;
    use iron_sheets_md::BlockKind;

    #[test]
    fn a_whole_file_becomes_one_fence() {
        for src in [
            "a -> b",
            "a -> b\n",
            "",
            "x: |md\n  ```rust\n  fn\n  ```\n|\n\n# c\n````\n",
        ] {
            let d = iron_sheets_md::parse(&fenced(src));
            assert_eq!(d.blocks.len(), 1, "{src:?}");
            let BlockKind::Code { lang, text } = &d.blocks[0].kind else {
                panic!("{:?}", d.blocks[0].kind);
            };
            assert_eq!(lang, "d2");
            assert_eq!(text.trim_end(), src.trim_end());
        }
    }
}
