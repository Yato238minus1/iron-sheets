use crate::i18n::{fill, tr};
use crate::settings_model::SettingsUi;
use crate::state::{AppState, CoreMut, Status};
use crate::theme_model::{ThemeModel, contrast_failures, problems, stack};
use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::paths::AppDirs;
use iron_sheets_core::themes::{self, ThemeFile};
use iron_sheets_core::watch::Watcher;

pub struct Loaded {
    pub theme_id: String,
    pub snippet_ids: Vec<String>,
    pub theme: Option<ThemeFile>,
    pub snippets: Vec<ThemeFile>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub auto: bool,
}

#[derive(Default)]
pub struct Live {
    pub rewatch: bool,
    chan: Option<(Sender<Loaded>, Receiver<Loaded>)>,
    watcher: Option<Watcher>,
    reported: Vec<String>,
}

impl Live {
    fn tx(&mut self) -> Sender<Loaded> {
        self.chan.get_or_insert_with(unbounded).0.clone()
    }

    pub fn watching(&self) -> bool {
        self.watcher.is_some()
    }
}

fn sorted(ids: &[String]) -> Vec<String> {
    let mut v = ids.to_vec();
    v.sort();
    v.dedup();
    v
}

pub fn load(dirs: &AppDirs, theme_id: &str, snippet_ids: &[String]) -> Loaded {
    let mut errors = Vec::new();
    let theme = if theme_id.is_empty() {
        None
    } else {
        themes::load(dirs, theme_id)
            .map_err(|e| errors.push(fill(tr("Theme: {error}"), &[("error", &e)])))
            .ok()
    };
    let snippet_ids = sorted(snippet_ids);
    let snippets: Vec<ThemeFile> = snippet_ids
        .iter()
        .filter_map(|id| {
            themes::load_snippet(dirs, id)
                .map_err(|e| errors.push(fill(tr("Snippet: {error}"), &[("error", &e)])))
                .ok()
        })
        .collect();
    let files = theme
        .iter()
        .map(|t| (tr("Theme {name}: {problems}"), t))
        .chain(
            snippets
                .iter()
                .map(|s| (tr("Snippet {name}: {problems}"), s)),
        );
    for (template, t) in files {
        let mut out = t.problems.clone();
        problems(&t.colors, "", &mut out);
        problems(&t.colors_dark, "dark.", &mut out);
        problems(&t.colors_light, "light.", &mut out);
        if !out.is_empty() {
            errors.push(fill(
                template,
                &[("name", &t.name), ("problems", &out.join("; "))],
            ));
        }
    }
    let warnings = contrast_warning(theme.as_ref(), &snippets)
        .into_iter()
        .collect();
    Loaded {
        theme_id: theme_id.to_string(),
        snippet_ids,
        theme,
        snippets,
        errors,
        warnings,
        auto: false,
    }
}

fn contrast_warning(theme: Option<&ThemeFile>, snippets: &[ThemeFile]) -> Option<String> {
    if theme.is_none() && snippets.is_empty() {
        return None;
    }
    let who = theme.map_or_else(
        || tr("Snippets").to_string(),
        |t| fill(tr("Theme {name}"), &[("name", &t.name)]),
    );
    [true, false].into_iter().find_map(|dark| {
        let mut m = ThemeModel::build(dark, false, 14.0, 15.0, true);
        let layers = theme
            .into_iter()
            .flat_map(|t| t.theme_layers(dark))
            .chain(snippets.iter().flat_map(|t| t.layers(dark)));
        m.apply_overrides(&stack(layers));
        let fails = contrast_failures(&m);
        let (name, ratio, min) = fails.first()?;
        let more = match fails.len() - 1 {
            0 => String::new(),
            n => fill(tr(" and {n} more"), &[("n", &n.to_string())]),
        };
        let mode = if dark { tr("dark") } else { tr("light") };
        Some(fill(
            tr("{who}: low contrast ({mode}): {name} {ratio}:1, needs {min}:1{more}"),
            &[
                ("who", &who),
                ("mode", mode),
                ("name", name),
                ("ratio", &format!("{ratio:.1}")),
                ("min", &min.to_string()),
                ("more", &more),
            ],
        ))
    })
}

pub(crate) fn install(
    settings: &mut SettingsUi,
    status: &mut Status,
    settings_gen: &mut u64,
    mut l: Loaded,
) {
    if l.auto {
        if l.theme.is_none() && !l.theme_id.is_empty() {
            l.theme = settings.theme.take();
        }
        for old in std::mem::take(&mut settings.snippets) {
            if l.snippet_ids.contains(&old.id) && !l.snippets.iter().any(|s| s.id == old.id) {
                l.snippets.push(old);
            }
        }
        l.snippets.sort_by(|a, b| a.id.cmp(&b.id));
    }
    let same = l.auto && settings.theme == l.theme && settings.snippets == l.snippets;
    settings.theme = l.theme;
    settings.snippets = l.snippets;
    let now: Vec<String> = l.errors.iter().chain(&l.warnings).cloned().collect();
    let before = std::mem::replace(&mut settings.theme_live.reported, now);
    let new = |m: &String| !(l.auto && before.contains(m));
    if same && !l.errors.iter().chain(&l.warnings).any(new) {
        return;
    }
    for e in l.errors.iter().filter(|m| new(m)) {
        status.error(e.clone());
    }
    for w in l.warnings.iter().filter(|m| new(m)) {
        status.info(w.clone());
    }
    *settings_gen += 1;
}

pub(crate) fn reload(state: &mut CoreMut<'_>) {
    state.settings.theme_list = None;
    state.settings.snippet_list = None;
    load_async(state);
}

pub(crate) fn load_async(state: &mut CoreMut<'_>) {
    let settings = &mut *state.settings;
    settings.theme_live.rewatch = true;
    let tx = settings.theme_live.tx();
    let (dirs, theme_id, ids, waker) = (
        state.dirs.clone(),
        state.config.theme_file.clone(),
        state.config.snippets.clone(),
        state.waker.clone(),
    );
    if let Err(e) = std::thread::Builder::new()
        .name("iron-sheets-themes".into())
        .spawn(move || {
            let _ = tx.send(load(&dirs, &theme_id, &ids));
            waker.wake();
        })
    {
        state.status.error(fill(
            tr("Cannot reload themes: {error}"),
            &[("error", &e.to_string())],
        ));
    }
}

pub fn poll<U>(st: &mut AppState<U>) -> bool {
    if std::mem::take(&mut st.settings.theme_live.rewatch) {
        rewatch(st);
    }
    let Some((_, rx)) = &st.settings.theme_live.chan else {
        return false;
    };
    let Some(l) = newest_matching(
        rx.try_iter(),
        &st.config.theme_file,
        &sorted(&st.config.snippets),
    ) else {
        return false;
    };
    if l.auto {
        st.settings.theme_list = None;
        st.settings.snippet_list = None;
    }
    install(&mut st.settings, &mut st.status, &mut st.settings_gen, l);
    true
}

fn newest_matching(
    items: impl Iterator<Item = Loaded>,
    theme_id: &str,
    snippet_ids: &[String],
) -> Option<Loaded> {
    items
        .filter(|l| l.theme_id == theme_id && l.snippet_ids == snippet_ids)
        .last()
}

fn rewatch<U>(st: &mut AppState<U>) {
    let live = &mut st.settings.theme_live;
    live.watcher = None;
    if (st.config.professional && st.config.pro_colors)
        || (st.config.theme_file.is_empty() && st.config.snippets.is_empty())
    {
        return;
    }
    let roots: Vec<_> = [themes::themes_dir(&st.dirs), themes::snippets_dir(&st.dirs)]
        .into_iter()
        .filter(|d| d.is_dir())
        .collect();
    if roots.is_empty() {
        return;
    }
    let tx = live.tx();
    let (dirs, theme_id, ids, waker) = (
        st.dirs.clone(),
        st.config.theme_file.clone(),
        st.config.snippets.clone(),
        st.waker.clone(),
    );
    live.watcher = Watcher::new(&roots, move |evs| {
        if evs.is_empty() {
            return;
        }
        let _ = tx.send(Loaded {
            auto: true,
            ..load(&dirs, &theme_id, &ids)
        });
        waker.wake();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: std::path::PathBuf, name: &str, text: &str) {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), text).unwrap();
    }

    #[test]
    fn the_derived_variant_of_a_one_variant_theme_is_contrast_checked() {
        let t = iron_sheets_core::themes::parse(
            "blue",
            "base = \"light\"\n[colors]\nlink = \"#0000ff\"\n",
        )
        .unwrap();
        let w = contrast_warning(Some(&t), &[]).unwrap_or_default();
        assert!(w.contains("(dark)"), "{w}");
        let fine = iron_sheets_core::themes::parse("s", "base = \"light\"\n").unwrap();
        assert_eq!(contrast_warning(Some(&fine), &[]), None);
    }

    #[test]
    fn watcher_reloads_do_not_repeat_messages_but_explicit_loads_do() {
        let (mut s, mut status, mut generation) = (SettingsUi::default(), Status::default(), 0);
        let l = |auto| Loaded {
            theme_id: String::new(),
            snippet_ids: Vec::new(),
            theme: None,
            snippets: Vec::new(),
            errors: vec!["e".into()],
            warnings: vec!["w".into()],
            auto,
        };
        install(&mut s, &mut status, &mut generation, l(true));
        install(&mut s, &mut status, &mut generation, l(true));
        assert_eq!(status.msgs.len(), 2);
        install(&mut s, &mut status, &mut generation, l(false));
        assert_eq!((status.msgs.len(), generation), (4, 2));
    }

    #[test]
    fn a_watcher_load_that_fails_keeps_the_files_it_had() {
        let (mut s, mut status, mut generation) = (SettingsUi::default(), Status::default(), 0);
        let file = |id: &str| ThemeFile {
            id: id.into(),
            ..ThemeFile::default()
        };
        s.theme = Some(file("t"));
        s.snippets = vec![file("a"), file("b")];
        let l = Loaded {
            theme_id: "t".into(),
            snippet_ids: vec!["a".into(), "b".into()],
            theme: None,
            snippets: vec![file("b")],
            errors: vec!["half written".into()],
            warnings: Vec::new(),
            auto: true,
        };
        install(&mut s, &mut status, &mut generation, l);
        assert_eq!(s.theme.map(|t| t.id).as_deref(), Some("t"));
        let ids: Vec<&str> = s.snippets.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn a_stale_result_after_a_fresh_one_does_not_hide_it() {
        let loaded = |ids: &[&str]| Loaded {
            theme_id: "t".into(),
            snippet_ids: ids.iter().map(std::string::ToString::to_string).collect(),
            theme: None,
            snippets: Vec::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
            auto: false,
        };
        let want = vec!["a".to_string(), "b".to_string()];
        let got = newest_matching(
            vec![loaded(&["a", "b"]), loaded(&["a"])].into_iter(),
            "t",
            &want,
        );
        assert_eq!(got.map(|l| l.snippet_ids), Some(want));
    }

    #[test]
    fn an_unchanged_watcher_load_keeps_the_generation() {
        let (mut s, mut status, mut generation) = (SettingsUi::default(), Status::default(), 0);
        let file = |id: &str| ThemeFile {
            id: id.into(),
            ..ThemeFile::default()
        };
        s.theme = Some(file("t"));
        let l = Loaded {
            theme_id: "t".into(),
            snippet_ids: Vec::new(),
            theme: Some(file("t")),
            snippets: Vec::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
            auto: true,
        };
        install(&mut s, &mut status, &mut generation, l);
        assert_eq!(generation, 0);
    }

    #[test]
    fn nothing_chosen_reads_nothing_and_warns_nothing() {
        let l = load(&AppDirs::at(std::path::Path::new("/nonexistent")), "", &[]);
        assert!(l.theme.is_none() && l.snippets.is_empty());
        assert!(l.errors.is_empty() && l.warnings.is_empty());
    }

    #[test]
    fn reports_bad_keys_missing_snippets_and_low_contrast_once_each() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(tmp.path());
        write(
            themes::themes_dir(&dirs),
            "dim.toml",
            "name = \"Dim\"\n[colors]\nfoo = \"#fff\"\neditor_text = \"#222\"\neditor_bg = \"#111\"\n[colors.dark]\nlink = 3\n",
        );
        write(
            themes::snippets_dir(&dirs),
            "b.toml",
            "[colors]\nmath = \"zz\"\n",
        );
        let ids = ["b".to_string(), "a".to_string(), "b".to_string()];
        let l = load(&dirs, "dim", &ids);
        assert_eq!(l.snippet_ids, ["a", "b"]);
        assert_eq!(l.snippets.len(), 1);
        assert_eq!(
            l.errors,
            [
                "Snippet: snippet \"a\" not found",
                "Theme Dim: dark.link is not a string; unknown key foo",
                "Snippet b: bad colour \"zz\" for math",
            ]
        );
        assert_eq!(l.warnings.len(), 1);
        assert!(
            l.warnings[0].starts_with("Theme Dim: low contrast (dark): ")
                && l.warnings[0].contains("needs 4.5:1"),
            "{:?}",
            l.warnings
        );
        let ok = load(&dirs, "sepia", &[]);
        assert!(
            ok.errors.is_empty() && ok.warnings.is_empty(),
            "{:?}",
            ok.warnings
        );
    }
}
