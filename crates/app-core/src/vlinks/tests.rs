use super::*;
use crate::modules::{DEFS, Registry};
use crate::test_support::NoopWaker;
use iron_sheets_core::FileKind;
use iron_sheets_core::links::Heading;
use std::time::Instant;

fn meta(rel: &str, title: Option<&str>, aliases: &[&str], headings: &[&str]) -> NoteMeta {
    let stem = Path::new(rel)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    NoteMeta {
        id: 0,
        path: Path::new("/r").join(rel),
        root: 0,
        rel: rel.into(),
        stem,
        kind: FileKind::Markdown,
        mtime_ms: 0,
        size: 0,
        title: title.map(String::from),
        headings: headings
            .iter()
            .map(|h| Heading {
                level: 2,
                text: h.to_string(),
                line: 0,
            })
            .collect(),
        links: Vec::new(),
        tags: Vec::new(),
        aliases: aliases
            .iter()
            .map(std::string::ToString::to_string)
            .collect(),
        file_args: Vec::new(),
    }
}

fn notes() -> Vec<NoteMeta> {
    vec![
        meta("Rust.md", None, &[], &["Ownership"]),
        meta("Typst Guide.md", Some("Typst Handbook"), &["typst"], &[]),
        meta("sub/Plan.md", None, &[], &[]),
        meta("other/Plan.md", None, &[], &[]),
        meta("drafts/Idea.md", None, &["ab"], &[]),
    ]
}

fn opts() -> Opts {
    Opts {
        min_len: 3,
        ..Opts::default()
    }
}

fn found(d: &Dict, text: &str, note: &str) -> Vec<(String, String)> {
    let mut hits = Vec::new();
    d.find(text, &[], Path::new(note), &mut hits);
    hits.iter()
        .map(|h| {
            let t = d.target(h.target).map(|t| t.link(&text[h.range.clone()]));
            (text[h.range.clone()].to_string(), t.unwrap_or_default())
        })
        .collect()
}

#[test]
fn names_titles_and_aliases_match_whole_words_in_any_case() {
    let n = notes();
    let d = Dict::build(n.iter(), &opts(), 1);
    assert_eq!(
        found(
            &d,
            "I like rust and the Typst guide, TYPST too. Rusty no.",
            "/r/x.md"
        ),
        [
            ("rust".into(), "[[Rust|rust]]".into()),
            ("Typst guide".into(), "[[Typst Guide|Typst guide]]".into()),
            ("TYPST".into(), "[[Typst Guide|TYPST]]".into()),
        ]
    );
    assert_eq!(
        found(&d, "see Typst Handbook", "/r/x.md"),
        [(
            "Typst Handbook".into(),
            "[[Typst Guide|Typst Handbook]]".into()
        )]
    );
    assert_eq!(found(&d, "Rust", "/r/x.md")[0].1, "[[Rust]]");
}

#[test]
fn a_shared_name_links_by_path_and_short_or_excluded_names_never_match() {
    let n = notes();
    let d = Dict::build(n.iter(), &opts(), 1);
    assert_eq!(
        found(&d, "the plan", "/r/x.md")[0].1,
        "[[sub/Plan.md|plan]]"
    );
    assert!(found(&d, "ab", "/r/x.md").is_empty(), "shorter than 3");
    let d = Dict::build(
        n.iter(),
        &Opts {
            min_len: 1,
            exclude: vec![" RUST ".into()],
            ..opts()
        },
        1,
    );
    assert!(found(&d, "rust", "/r/x.md").is_empty());
    assert_eq!(found(&d, "ab", "/r/x.md").len(), 1);
}

#[test]
fn file_names_win_over_titles_and_attachments_and_unsafe_names_are_left_out() {
    let mut img = meta("logo.md", None, &[], &[]);
    img.kind = FileKind::Image;
    let n = [
        meta("A.md", Some("Plan"), &["C# notes", "x|y"], &[]),
        meta("Plan.md", None, &[], &[]),
        img,
    ];
    let d = Dict::build(n.iter(), &opts(), 1);
    assert_eq!(found(&d, "Plan", "/r/x.md")[0].1, "[[Plan]]");
    assert!(found(&d, "logo C# notes x|y", "/r/x.md").is_empty());
}

#[test]
fn options_change_what_matches() {
    let n = notes();
    let d = Dict::build(n.iter(), &opts(), 1);
    assert!(found(&d, "rust", "/r/Rust.md").is_empty(), "no self links");
    assert!(found(&d, "Rustacean ownership", "/r/x.md").is_empty());
    let o = Opts {
        self_links: true,
        headings: true,
        ..opts()
    };
    let d = Dict::build(n.iter(), &o, 1);
    assert_eq!(found(&d, "rust", "/r/Rust.md").len(), 1);
    assert_eq!(
        found(&d, "ownership", "/r/x.md")[0].1,
        "[[Rust#Ownership|ownership]]"
    );
    let starts = Opts {
        words: VlinkWords::Start,
        ..opts()
    };
    let d = Dict::build(n.iter(), &starts, 1);
    assert_eq!(found(&d, "Rustacean xrust", "/r/x.md").len(), 1);
    let any = Opts {
        words: VlinkWords::Any,
        ..opts()
    };
    let d = Dict::build(n.iter(), &any, 1);
    assert_eq!(found(&d, "Rustacean xrust", "/r/x.md").len(), 2);
    let case = Opts {
        case_sensitive: true,
        ..opts()
    };
    let d = Dict::build(n.iter(), &case, 1);
    assert_eq!(found(&d, "rust Rust", "/r/x.md").len(), 1);
}

#[test]
fn only_these_folders_that_match_no_folder_link_to_nothing() {
    let n = notes();
    let with = |folders: &[&str]| Opts {
        folders: folders
            .iter()
            .map(std::string::ToString::to_string)
            .collect(),
        ..opts()
    };
    for f in [&["nomatch"][..], &["/"], &["\\", " "], &["nomatch", ""]] {
        assert!(Dict::build(n.iter(), &with(f), 1).is_empty(), "{f:?}");
    }
    for f in [&[][..], &["", "  "]] {
        assert!(
            !Dict::build(n.iter(), &with(f), 1).is_empty(),
            "{f:?} = all"
        );
    }
}

#[test]
fn folder_scope_limits_the_targets_and_skip_ranges_are_respected() {
    let n = notes();
    let only = Opts {
        folders: vec!["sub/".into()],
        ..opts()
    };
    let d = Dict::build(n.iter(), &only, 1);
    assert_eq!(
        found(&d, "Plan Rust", "/r/x.md"),
        [("Plan".into(), "[[sub/Plan.md|Plan]]".into())],
        "a stem shared with a note out of scope still links by path"
    );
    let not = Opts {
        exclude_folders: vec!["sub".into(), "other\\".into()],
        ..opts()
    };
    let d = Dict::build(n.iter(), &not, 1);
    assert!(found(&d, "plan", "/r/x.md").is_empty());
    let d = Dict::build(n.iter(), &opts(), 1);
    let mut hits = Vec::new();
    let skip = std::slice::from_ref(&(0..6));
    d.find("`rust` rust", skip, Path::new("/r/x.md"), &mut hits);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].range, 7..11);
}

#[test]
fn unicode_case_folding_keeps_byte_offsets() {
    let n = [meta("Über Ärger.md", None, &[], &[])];
    let d = Dict::build(n.iter(), &opts(), 1);
    let text = "İ über ärger";
    let mut hits = Vec::new();
    d.find(text, &[], Path::new("/r/x.md"), &mut hits);
    assert_eq!(hits.len(), 1);
    assert_eq!(&text[hits[0].range.clone()], "über ärger");
}

#[test]
fn a_rejected_longest_name_falls_back_to_a_shorter_one_at_the_same_start() {
    let n = [
        meta("foo bar.md", None, &[], &[]),
        meta("foo.md", None, &[], &[]),
        meta("Größe Maß.md", None, &[], &[]),
        meta("Größe.md", None, &[], &[]),
    ];
    let d = Dict::build(n.iter(), &opts(), 1);
    assert_eq!(
        found(&d, "foo barx and foo bar", "/r/x.md"),
        [
            ("foo".into(), "[[foo]]".into()),
            ("foo bar".into(), "[[foo bar]]".into())
        ]
    );
    assert_eq!(
        found(&d, "die größe maßx", "/r/x.md"),
        [("größe".into(), "[[Größe|größe]]".into())]
    );
    let mut hits = Vec::new();
    d.find(
        "foo bar",
        std::slice::from_ref(&(4..7)),
        Path::new("/r/x.md"),
        &mut hits,
    );
    assert_eq!(
        hits,
        [Hit {
            range: 0..3,
            target: 1
        }],
        "a skip range rejects only the longer name"
    );
    assert!(
        found(&d, "foo bar", "/r/foo bar.md").is_empty(),
        "the note's own name is not cut down to a prefix"
    );
    assert_eq!(
        found(&d, "foo barx", "/r/foo bar.md"),
        [("foo".into(), "[[foo]]".into())],
        "an own name that fails the word rule falls back like any other"
    );
}

fn with_dict(d: Dict) -> VLinks {
    VLinks {
        dict: Some(Arc::new(d)),
        ..VLinks::default()
    }
}

fn decorated(m: &VLinks, line: &str, skip: &[Range<usize>]) -> Vec<String> {
    let mut out = Vec::new();
    m.decorate(Path::new("/r/x.md"), line, skip, &mut out);
    out.iter()
        .map(|d| line[d.range.clone()].to_string())
        .collect()
}

#[test]
fn the_editor_matches_names_split_by_emphasis_and_maps_hits_to_the_source() {
    let mut n = notes();
    n.push(meta("Über Ärger.md", None, &[], &[]));
    let m = with_dict(Dict::build(n.iter(), &opts(), 1));
    assert_eq!(decorated(&m, "**Typst** Guide", &[]), ["Typst** Guide"]);
    assert_eq!(
        decorated(&m, "see ~~Typst~~ _guide_ and _rust_, ==rust==", &[]),
        ["Typst~~ _guide", "rust", "rust"]
    );
    assert_eq!(decorated(&m, "**Typst Guide**", &[]), ["Typst Guide"]);
    assert_eq!(decorated(&m, "ein **Über** ärger", &[]), ["Über** ärger"]);
    assert!(
        decorated(&m, "**Rust**acean", &[]).is_empty(),
        "the word rule sees the text without markup"
    );
    assert!(decorated(&m, "`**rust**`", std::slice::from_ref(&(0..10))).is_empty());
    assert_eq!(
        decorated(&m, "**Typst** Guide", std::slice::from_ref(&(10..15))),
        ["Typst"],
        "skip ranges keep their place"
    );
    assert_eq!(decorated(&m, "un**closed rust", &[]), ["rust"]);
    let line = "x **Typst** Guide";
    let text = format!("{line}\n");
    decorated(&m, line, &[]);
    assert_eq!(
        m.link_in(Path::new("/r/x.md"), &text, 9).map(|h| h.0),
        Some(4..17),
        "a click on the markup inside the name hits it"
    );
}

fn started() -> (VLinks, Arc<dyn Waker>) {
    let waker: Arc<dyn Waker> = Arc::new(NoopWaker);
    let mut m = VLinks::default();
    m.configure(opts());
    m.start(&mut ModuleCx {
        waker: &waker,
        commands: &mut Vec::new(),
    });
    (m, waker)
}

struct NoPlatform;
impl crate::platform::Platform for NoPlatform {
    fn waker(&self) -> Arc<dyn Waker> {
        Arc::new(NoopWaker)
    }
    fn clipboard_set(&mut self, _: &str) {}
    fn close_window(&mut self) {}
    fn set_title(&mut self, _: &str) {}
}

fn workspace() -> (tempfile::TempDir, crate::state::AppState) {
    crate::test_support::state_with(&[
        ("Rust.md", "# Rust\n"),
        ("Typst Guide.md", "---\naliases: [typst]\n---\n"),
        ("a.md", "I like rust.\n"),
    ])
}

fn wait_dict(m: &mut VLinks) {
    let t = Instant::now();
    while !m.poll() {
        assert!(t.elapsed() < Duration::from_secs(10), "dictionary built");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_module_builds_off_thread_decorates_and_finds_the_hit_under_a_position() {
    let (_d, state) = workspace();
    let (mut m, _w) = started();
    let mut out = Vec::new();
    let p = Path::new("/r/x.md");
    assert!(!m.decorate(p, "rust", &[], &mut out) && out.is_empty());
    let ix = state.indexer.index();
    m.feed(&ix);
    assert_eq!(m.in_flight(), 1);
    m.feed(&ix);
    let g0 = m.generation();
    wait_dict(&mut m);
    assert!(m.generation() > g0 && m.in_flight() == 0);
    let line = "a rust b";
    assert!(!m.decorate(p, line, &[], &mut out));
    assert_eq!(out, [Deco::new(2..6, DecoStyle::VirtualLink)]);
    let text = format!("x\n{line}\n");
    let (r, t) = m.link_in(p, &text, 7).expect("hit on the last letter");
    assert_eq!((r, t.note.as_str()), (4..8, "Rust"));
    assert!(m.link_in(p, &text, 3).is_none() && m.link_in(p, &text, 8).is_none());
    let fresh = "`rust` and rust";
    assert!(
        m.link_in(p, fresh, 12).is_none(),
        "a line that was not drawn has no clickable link"
    );
    m.decorate(p, fresh, std::slice::from_ref(&(0..6)), &mut Vec::new());
    assert!(
        m.link_in(p, fresh, 2).is_none(),
        "skipped code is not a link"
    );
    assert_eq!(m.link_in(p, fresh, 12).map(|h| h.0), Some(11..15));
    m.configure(Opts {
        exclude: vec!["rust".into()],
        ..opts()
    });
    m.feed(&ix);
    wait_dict(&mut m);
    out.clear();
    m.decorate(p, line, &[], &mut out);
    assert!(out.is_empty(), "the new options apply after the rebuild");
    let g = m.generation();
    m.configure(Opts {
        exclude: vec!["rust".into()],
        min_len: 2,
        ..opts()
    });
    m.feed(&ix);
    let t = Instant::now();
    while m.in_flight() > 0 {
        assert!(t.elapsed() < Duration::from_secs(10), "rebuilt");
        m.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        m.generation(),
        g,
        "the same names keep the dictionary and the laid-out lines"
    );
}

#[test]
fn a_disabled_module_is_not_built_and_its_thread_ends_when_disabled() {
    let waker: Arc<dyn Waker> = Arc::new(NoopWaker);
    let mut cmds = Vec::new();
    let mut cx = ModuleCx {
        waker: &waker,
        commands: &mut cmds,
    };
    let mut r = Registry::default();
    let mut cfg = AppConfig::default();
    assert!(!cfg.module_vlinks, "off by default");
    r.go_live(&mut cx);
    r.sync(DEFS, &cfg, &mut cx);
    assert!(!r.enabled(VLINKS) && r.get::<VLinks>(VLINKS).is_none());
    let others = Arc::strong_count(&waker);
    cfg.module_vlinks = true;
    r.sync(DEFS, &cfg, &mut cx);
    assert!(r.enabled(VLINKS) && r.decorates());
    assert_eq!(Arc::strong_count(&waker), others + 1, "the worker runs");
    cfg.module_vlinks = false;
    r.sync(DEFS, &cfg, &mut cx);
    let t = Instant::now();
    while Arc::strong_count(&waker) > others {
        assert!(t.elapsed() < Duration::from_secs(10), "worker ended");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run(state: &mut crate::state::AppState, c: Command) {
    let _ = crate::command::execute(state, &mut NoPlatform, c);
    for c in std::mem::take(&mut state.commands) {
        let _ = crate::command::execute(state, &mut NoPlatform, c);
    }
}

fn turn_on(state: &mut crate::state::AppState) -> &mut VLinks {
    state.config.module_vlinks = true;
    crate::settings_model::apply(state, false);
    state.modules.go_live(&mut ModuleCx {
        waker: &state.waker,
        commands: &mut state.commands,
    });
    feed(state);
    let m = state.modules.get_mut::<VLinks>(VLINKS).expect("module on");
    wait_dict(m);
    m
}

#[test]
fn convert_writes_the_real_link_as_one_undo_step() {
    let (_d, mut state) = workspace();
    crate::test_support::activate_tab(&mut state, "a.md");
    let p = state.vault_path("a.md");
    let _ = state.docs.open(&p);
    let ti = state.tabs.active.unwrap_or_default();
    state.tabs.tabs[ti].cursor = Some(9..9);
    run(&mut state, Command::ConvertVirtualLink);
    assert!(
        state
            .docs
            .get(&p)
            .is_some_and(|d| d.text == "I like rust.\n"),
        "module off: nothing"
    );
    let mut out = Vec::new();
    turn_on(&mut state).decorate(&p, "I like rust.", &[], &mut out);
    run(&mut state, Command::ConvertVirtualLink);
    let doc = state.docs.get_mut(&p).expect("doc");
    assert_eq!(doc.text, "I like [[Rust|rust]].\n");
    assert!(doc.undo().is_some());
    assert_eq!(doc.text, "I like rust.\n");
}

#[test]
fn convert_of_a_name_split_by_emphasis_writes_a_balanced_plain_link() {
    for (line, caret, want) in [
        ("A **Typst** Guide.", 5, "A [[Typst Guide]]."),
        ("A **Typst Guide** here.", 5, "A **[[Typst Guide]]** here."),
        (
            "**Read the Typst** Guide.",
            12,
            "**Read the** [[Typst Guide]].",
        ),
        ("Typst **Guide here**", 2, "[[Typst Guide]] **here**"),
        ("_**Typst**_ Guide", 4, "[[Typst Guide]]"),
        (
            "_**Read the Typst**_ Guide",
            13,
            "_**Read the**_ [[Typst Guide]]",
        ),
        ("Ein **Über** ärger.", 8, "Ein [[Über Ärger|Über ärger]]."),
    ] {
        let (_d, mut state) = crate::test_support::state_with(&[
            ("Typst Guide.md", "# T\n"),
            ("Über Ärger.md", "# U\n"),
            ("b.md", &format!("{line}\n")),
        ]);
        crate::test_support::activate_tab(&mut state, "b.md");
        let p = state.vault_path("b.md");
        let _ = state.docs.open(&p);
        let ti = state.tabs.active.unwrap_or_default();
        state.tabs.tabs[ti].cursor = Some(caret..caret);
        turn_on(&mut state).decorate(&p, line, &[], &mut Vec::new());
        run(&mut state, Command::ConvertVirtualLink);
        assert_eq!(
            state.docs.get(&p).map(|d| d.text.as_str()),
            Some(format!("{want}\n").as_str()),
            "{line}"
        );
        let caret = want.find("]]").map(|i| i + 2);
        assert_eq!(
            state.tabs.tabs[ti].pending_cursor,
            caret.map(|c| c..c),
            "caret right after the link: {line}"
        );
    }
}

#[test]
#[ignore = "measurement: cargo test -p iron-sheets-app-core --release vlinks_build_time -- --ignored --nocapture"]
fn vlinks_build_time() {
    for n in [2_000usize, 20_000] {
        let notes: Vec<NoteMeta> = (0..n)
            .map(|i| {
                meta(
                    &format!("f{}/Note {i} Ünï.md", i % 100),
                    Some(&format!("Title of note {i}")),
                    &[&format!("alias{i}")],
                    &[&format!("Heading {i} one"), &format!("Heading {i} two")],
                )
            })
            .collect();
        for headings in [false, true] {
            let o = Opts { headings, ..opts() };
            let t = Instant::now();
            let d = Dict::build(notes.iter(), &o, 1);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            let text =
                "Some prose that mentions Note 42 Ünï and alias7 and nothing else. ".repeat(1600);
            let t = Instant::now();
            let mut hits = Vec::new();
            d.find(&text, &[], Path::new("/r/x.md"), &mut hits);
            let find_ms = t.elapsed().as_secs_f64() * 1e3;
            println!(
                "notes {n} headings {headings}: {} names, build {ms:.1} ms, find in {} KB {find_ms:.2} ms ({} hits)",
                d.len(),
                text.len() / 1024,
                hits.len()
            );
        }
    }
}

#[test]
#[ignore = "measurement: cargo test -p iron-sheets-app-core --release vlinks_line_time -- --ignored --nocapture"]
fn vlinks_line_time() {
    let notes: Vec<NoteMeta> = (0..2000)
        .map(|i| meta(&format!("many/Filler note {i}.md"), None, &[], &[]))
        .chain(
            ["Ideas", "Lorem", "Section", "Paragraph", "quote"]
                .map(|s| meta(&format!("{s}.md"), None, &[], &[])),
        )
        .collect();
    let m = with_dict(Dict::build(notes.iter(), &opts(), 1));
    let plain = "Paragraph 7: Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor [[Ideas]] and code and a link to the Section.";
    let marked = "Paragraph 7: Lorem ipsum dolor sit amet, **consectetur** adipiscing elit, sed do eiusmod tempor [[Ideas]] and `code` and a [link](https://example.org).";
    for (name, line) in [("plain", plain), ("markup", marked)] {
        let runs = 20_000;
        let mut out = Vec::new();
        let t = Instant::now();
        for _ in 0..runs {
            m.lines.borrow_mut().clear();
            out.clear();
            m.decorate(Path::new("/r/x.md"), line, &[], &mut out);
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / f64::from(runs);
        println!(
            "decorate one uncached {name} line ({} bytes): {us:.2} us ({} hits)",
            line.len(),
            out.len()
        );
    }
}

#[test]
fn excluded_words_that_name_no_link_target_are_reported() {
    let o = Opts {
        exclude: vec![
            "rust".into(),
            "TYPST".into(),
            "Ownership".into(),
            "Rsut".into(),
            " ".into(),
        ],
        ..opts()
    };
    let n = notes();
    assert_eq!(unused_excludes(n.iter(), &o), ["Ownership", "Rsut"]);
    let o = Opts {
        headings: true,
        ..o
    };
    assert_eq!(unused_excludes(n.iter(), &o), ["Rsut"]);
}
