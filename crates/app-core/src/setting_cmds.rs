use crate::command::{Command, all_commands};
use crate::i18n::{fill, tr};
use crate::settings_model::{ITEMS, Item, Kind, Section};
use crate::state::CoreMut;
use crate::tabs::Tabs;
use iron_sheets_core::config::AppConfig;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static LILEX: AtomicBool = AtomicBool::new(true);

pub fn set_lilex_available(on: bool) {
    LILEX.store(on, Ordering::Relaxed);
}

pub fn choice_offered(id: &str, cfg: &AppConfig) -> bool {
    match id {
        "lilex" => LILEX.load(Ordering::Relaxed),
        "live" => cfg.module_live,
        _ => true,
    }
}

pub enum Target {
    Toggle(&'static Item),
    Choose(&'static Item, &'static str, &'static str),
    Page(Section),
}

pub struct SettingCmd {
    pub id: String,
    pub target: Target,
}

pub fn setting_cmds() -> &'static [SettingCmd] {
    static LIST: OnceLock<Vec<SettingCmd>> = OnceLock::new();
    LIST.get_or_init(|| {
        let pages = Section::ALL.iter().map(|&s| SettingCmd {
            id: format!("settings.page:{}", s.title()),
            target: Target::Page(s),
        });
        let rows = ITEMS.iter().flat_map(|it| {
            let label = it.label.trim();
            match &it.kind {
                Kind::Bool(_) => vec![SettingCmd {
                    id: format!("setting:{label}"),
                    target: Target::Toggle(it),
                }],
                Kind::Choice(_, list) => list
                    .iter()
                    .map(|&(id, name)| SettingCmd {
                        id: format!("setting:{label}={id}"),
                        target: Target::Choose(it, id, name),
                    })
                    .collect(),
                _ => Vec::new(),
            }
        });
        pages.chain(rows).collect()
    })
}

fn row_title(it: &Item) -> String {
    let label = tr(it.label).trim();
    if it.restart {
        fill(tr("{label} (applies after restart)"), &[("label", label)])
    } else {
        label.to_string()
    }
}

impl SettingCmd {
    pub fn title(&self) -> String {
        match self.target {
            Target::Toggle(it) => row_title(it),
            Target::Choose(it, _, name) => format!("{}: {}", row_title(it), tr(name)),
            Target::Page(s) => fill(tr("Open settings: {page}"), &[("page", tr(s.title()))]),
        }
    }

    pub fn offered(&self, cfg: &AppConfig) -> bool {
        match self.target {
            Target::Choose(it, id, _) => {
                choice_offered(id, cfg) && !crate::settings_model::row_off(cfg, it.label)
            }
            Target::Toggle(it) => !crate::settings_model::row_off(cfg, it.label),
            Target::Page(_) => true,
        }
    }

    pub fn section(&self) -> Section {
        match self.target {
            Target::Toggle(it) | Target::Choose(it, ..) => it.section,
            Target::Page(s) => s,
        }
    }

    pub fn state_hint(&self, cfg: &mut AppConfig) -> &'static str {
        match self.target {
            Target::Toggle(Item {
                kind: Kind::Bool(f),
                ..
            }) => {
                if *f(cfg) {
                    tr("On")
                } else {
                    tr("Off")
                }
            }
            Target::Choose(
                Item {
                    kind: Kind::Choice(f, _),
                    ..
                },
                id,
                _,
            ) if f(cfg).id() == id => tr("Current"),
            _ => "",
        }
    }

    pub fn command(&self) -> Command {
        match self.target {
            Target::Toggle(it) => Command::SetSetting {
                label: it.label,
                value: None,
            },
            Target::Choose(it, id, _) => Command::SetSetting {
                label: it.label,
                value: Some(id),
            },
            Target::Page(s) => Command::OpenSettingsAt(s),
        }
    }
}

pub(crate) fn run(state: &mut CoreMut<'_>, label: &str, value: Option<&str>) {
    let Some(it) = ITEMS.iter().find(|it| it.label == label) else {
        return;
    };
    let shown = |c: &AppConfig| crate::effective::effective(c, None, &[]).into_owned();
    let before = state.config.professional.then(|| shown(state.config));
    match (&it.kind, value) {
        (Kind::Bool(f), None) => *f(state.config) ^= true,
        (Kind::Choice(f, _), Some(v)) => f(state.config).set_id(v),
        _ => return,
    }
    if it.restart {
        state.status.info(row_title(it));
    } else if before.is_some_and(|b| b == shown(state.config)) {
        state.status.info(tr(
            "Professional mode is on: appearance settings apply when you turn it off",
        ));
    }
    state.touch_config();
    crate::settings_model::apply_inner(state, false);
    state.route_config(false);
}

pub fn entry_title(id: &str) -> Option<String> {
    all_commands()
        .iter()
        .find(|c| c.id == id)
        .map(|c| tr(c.title).to_string())
        .or_else(|| {
            setting_cmds()
                .iter()
                .find(|c| c.id == id)
                .map(SettingCmd::title)
        })
}

pub fn entry_command(id: &str, cfg: &AppConfig, tabs: &Tabs) -> Option<Command> {
    match all_commands().iter().find(|c| c.id == id) {
        Some(c) if crate::command::hidden(cfg, c.id) => None,
        Some(c) => (c.make)(tabs),
        None => setting_cmds()
            .iter()
            .find(|c| c.id == id && c.offered(cfg))
            .map(SettingCmd::command),
    }
}

pub fn entry_off(id: &str, cfg: &AppConfig) -> bool {
    crate::command::hidden(cfg, id) || setting_cmds().iter().any(|c| c.id == id && !c.offered(cfg))
}

pub fn newtab_entries(cfg: &AppConfig) -> impl Iterator<Item = (&'static str, String)> + '_ {
    let empty = Tabs::default();
    all_commands()
        .iter()
        .filter(move |c| !crate::command::hidden(cfg, c.id) && (c.make)(&empty).is_some())
        .map(|c| (c.id, tr(c.title).to_string()))
        .chain(
            setting_cmds()
                .iter()
                .filter(|c| c.offered(cfg))
                .map(|c| (c.id.as_str(), c.title())),
        )
}

pub fn newtab_label(id: &str) -> Option<String> {
    let own = match id {
        "file.new_untitled" => tr("Empty note (start typing)"),
        "web.new" => tr("Browser tab"),
        _ => return entry_title(id),
    };
    entry_title(id).map(|_| own.to_string())
}

pub fn newtab_button(id: &str, cfg: &AppConfig, tabs: &Tabs) -> Option<(String, Command)> {
    let cmd = entry_command(id, cfg, tabs)?;
    #[cfg(feature = "webview")]
    let cmd = match cmd {
        Command::OpenWeb { url, .. } => Command::OpenWeb {
            url,
            new_tab: false,
        },
        c => c,
    };
    Some((newtab_label(id)?, cmd))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(id: &str) -> &'static SettingCmd {
        setting_cmds()
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    }

    #[test]
    fn every_bool_and_choice_setting_and_every_page_is_a_command_with_a_unique_id() {
        let bools = ITEMS
            .iter()
            .filter(|it| matches!(it.kind, Kind::Bool(_)))
            .count();
        let choices: usize = ITEMS
            .iter()
            .map(|it| match it.kind {
                Kind::Choice(_, l) => l.len(),
                _ => 0,
            })
            .sum();
        let all = setting_cmds();
        assert_eq!(all.len(), Section::ALL.len() + bools + choices);
        let mut ids: Vec<&str> = all.iter().map(|c| c.id.as_str()).collect();
        ids.extend(all_commands().iter().map(|c| c.id));
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "ids are unique");
        let ln = find("setting:Show line numbers");
        assert_eq!(ln.title(), "Show line numbers");
        assert_eq!(find("setting:Dark mode=dark").title(), "Dark mode: Dark");
        assert_eq!(
            find("settings.page:Editor").title(),
            "Open settings: Editor"
        );
        let mut cfg = AppConfig {
            show_line_numbers: false,
            ..Default::default()
        };
        assert_eq!(ln.state_hint(&mut cfg), "Off");
        cfg.show_line_numbers = true;
        assert_eq!(ln.state_hint(&mut cfg), "On");
    }

    #[test]
    fn lilex_is_offered_only_when_the_frontend_has_it() {
        let lilex = "setting:Editor font=lilex";
        assert!(find(lilex).offered(&AppConfig::default()));
        set_lilex_available(false);
        let gone = !find(lilex).offered(&AppConfig::default())
            && !newtab_entries(&AppConfig::default()).any(|(id, _)| id == lilex)
            && entry_command(lilex, &AppConfig::default(), &Tabs::default()).is_none();
        set_lilex_available(true);
        assert!(gone);
    }

    #[test]
    fn the_picker_offers_only_what_an_empty_tab_can_run() {
        let ids: Vec<&str> = newtab_entries(&AppConfig::default()).map(|e| e.0).collect();
        assert!(ids.contains(&"file.new_note") && ids.contains(&"setting:Show line numbers"));
        assert!(!ids.contains(&"file.save"));
    }

    #[test]
    fn setting_ids_are_pinned_so_a_renamed_row_needs_a_migration() {
        let pinned: Vec<&str> = include_str!("setting_ids.txt").lines().collect();
        let mut missing: Vec<&str> = setting_cmds()
            .iter()
            .map(|c| c.id.as_str())
            .filter(|id| !pinned.contains(id))
            .collect();
        if std::env::var_os("SETTING_IDS_BLESS").is_some() && !missing.is_empty() {
            let mut all = pinned.clone();
            all.append(&mut missing);
            all.sort_unstable();
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/setting_ids.txt");
            std::fs::write(path, all.join("\n") + "\n").expect("write setting_ids.txt");
            return;
        }
        assert!(
            missing.is_empty(),
            "new or renamed setting ids {missing:?}: stored new-tab buttons and recent commands use them; migrate renamed ones in the config load, then add the new ids to src/setting_ids.txt (SETTING_IDS_BLESS=1)"
        );
    }

    #[test]
    fn buttons_have_page_labels_palette_titles_or_nothing() {
        let tabs = crate::tabs::Tabs::default();
        let (label, cmd) =
            newtab_button("file.new_note", &AppConfig::default(), &tabs).expect("new note");
        assert_eq!(label, "New note...");
        assert!(matches!(cmd, crate::command::Command::NewNote { .. }));
        assert_eq!(
            newtab_button("edit.palette", &AppConfig::default(), &tabs)
                .map(|b| b.0)
                .as_deref(),
            Some("Command palette...")
        );
        assert_eq!(
            newtab_button("setting:Show line numbers", &AppConfig::default(), &tabs)
                .map(|b| b.0)
                .as_deref(),
            Some("Show line numbers")
        );
        assert!(newtab_button("no.such.command", &AppConfig::default(), &tabs).is_none());
        assert!(
            newtab_button("file.save", &AppConfig::default(), &tabs).is_none(),
            "needs a note"
        );
        assert_eq!(
            newtab_label("file.save").as_deref(),
            Some("Save"),
            "Settings still names it"
        );
        assert_eq!(newtab_label("web.new").is_some(), cfg!(feature = "webview"));
        #[cfg(feature = "webview")]
        assert!(matches!(
            newtab_button("web.new", &AppConfig::default(), &tabs),
            Some((_, crate::command::Command::OpenWeb { new_tab: false, .. }))
        ));
    }
}
