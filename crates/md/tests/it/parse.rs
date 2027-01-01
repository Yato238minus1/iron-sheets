use crate::common::*;
use iron_sheets_md::*;

fn kinds(doc: &Document) -> Vec<&'static str> {
    doc.blocks
        .iter()
        .map(|b| match &b.kind {
            BlockKind::Paragraph(_) => "p",
            BlockKind::Heading { .. } => "h",
            BlockKind::Code { .. } => "code",
            BlockKind::Math { .. } => "math",
            BlockKind::Typst { .. } => "typst",
            BlockKind::Table { .. } => "table",
            BlockKind::Rule => "rule",
            BlockKind::Image { .. } => "img",
            BlockKind::Embed { .. } => "embed",
            BlockKind::Html { .. } => "html",
            BlockKind::FrontMatter { .. } => "fm",
        })
        .collect()
}

fn styles_of(i: &Inlines, s: Style) -> Vec<&str> {
    i.spans
        .iter()
        .filter(|sp| sp.style.contains(s))
        .map(|sp| &i.text[sp.range.start as usize..sp.range.end as usize])
        .collect()
}

#[test]
fn a_table_row_ends_with_its_last_written_cell() {
    let text = format!("|{}\n|{}\n", "a|".repeat(1000), "-|".repeat(1000));
    let d = parse(&format!("{text}{}| |x|\n| | |\n", "a|\n".repeat(400)));
    let BlockKind::Table { header, rows, .. } = &d.blocks[0].kind else {
        panic!("{:?}", d.blocks[0].kind);
    };
    assert_eq!((header.len(), rows.len()), (1000, 402));
    let texts = |r: &[Inlines]| r.iter().map(|c| c.text.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&rows[399]), ["a"]);
    assert_eq!(texts(&rows[400]), ["", "x"]);
    assert_eq!((rows[0].capacity(), rows[401].capacity()), (1, 0));
}

#[test]
fn rich_document_invariants() {
    let d = parse_checked(RICH);
    assert!(d.blocks.len() > 30);
}

#[test]
fn empty_and_trivial() {
    for t in ["", "\n", "\n\n\n", " ", "a", "a\n"] {
        parse_checked(t);
    }
    assert_eq!(parse("").line_count, 1);
    assert_eq!(parse("a\n").line_count, 2);
    assert!(parse("").blocks.is_empty());
}

#[test]
fn headings_and_outline() {
    let t = "# One\n\ntext\n\nTwo\n---\n\n### Three `code` and *em*\n\n# One\n";
    let d = parse_checked(t);
    let o: Vec<_> = d.outline().collect();
    assert_eq!(
        o,
        vec![
            (1, "One", 0),
            (2, "Two", 4),
            (3, "Three code and em", 7),
            (1, "One", 9)
        ]
    );
    let slugs: Vec<_> = d
        .blocks
        .iter()
        .filter_map(|b| match &b.kind {
            BlockKind::Heading { slug, .. } => Some(slug.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(slugs, ["one", "two", "three-code-and-em", "one-1"]);
    assert_eq!(d.find_heading("two"), Some(2));
    assert_eq!(d.find_heading("TWO"), Some(2));
    assert_eq!(d.find_heading("three-code-and-em"), Some(3));
    assert_eq!(d.find_heading("Three code and em"), Some(3));
    assert_eq!(d.find_heading("One"), Some(0));
    assert_eq!(d.find_heading("one-1"), Some(4));
    assert_eq!(d.find_heading("nope"), None);
}

#[test]
fn heading_links_match_text_first_then_slugs() {
    let titles = ["My **Heading**!", "Other", "My Heading", "[a link](x.md)"];
    let at = |name| iron_sheets_md::model::heading_index(&titles, name);
    assert_eq!(at("my heading"), Some(2));
    assert_eq!(at("my-heading"), Some(0));
    assert_eq!(at("my-heading-1"), Some(2));
    assert_eq!(at("a link"), Some(3));
    assert_eq!(at("[a link](x.md)"), Some(3));
    assert_eq!(at("nope"), None);
    let marked = [
        "**Bold** one",
        "_Em_ two",
        "`a_b` code",
        "Bold one",
        "[[Page|Shown]]",
    ];
    let at = |name| iron_sheets_md::model::heading_index(&marked, name);
    assert_eq!(at("bold one"), Some(0));
    assert_eq!(at("bold-one-1"), Some(3));
    assert_eq!(at("em two"), Some(1));
    assert_eq!(at("em-two"), Some(1));
    assert_eq!(at("a_b code"), Some(2));
    assert_eq!(at("shown"), Some(4));
    let live = "## Part\na\n## Part\nb\n";
    let sec = iron_sheets_md::live::heading_section(live, "part-1", None);
    assert_eq!(sec.map(|r| &live[r]), Some("## Part\nb\n"));
}

#[test]
fn block_at_line_binary_search() {
    let t = "# A\n\npara\nlines\n\n```\ncode\n```\n";
    let d = parse_checked(t);
    assert_eq!(d.block_at_line(0), Some(0));
    assert_eq!(d.block_at_line(1), None);
    assert_eq!(d.block_at_line(2), Some(1));
    assert_eq!(d.block_at_line(3), Some(1));
    assert_eq!(d.block_at_line(4), None);
    assert_eq!(d.block_at_line(5), Some(2));
    assert_eq!(d.block_at_line(7), Some(2));
    assert_eq!(d.block_at_line(99), None);
    for l in 0..d.line_count {
        if let Some(i) = d.block_at_line(l) {
            assert!(d.blocks[i].lines.contains(&l));
        }
    }
}

#[test]
fn front_matter() {
    let d = parse_checked("---\ntitle: x\ntags: [a]\n---\n\n# H\n");
    assert_eq!(kinds(&d), ["fm", "h"]);
    assert_eq!(d.blocks[0].lines, 0..4);
    match &d.blocks[0].kind {
        BlockKind::FrontMatter { text } => assert_eq!(text, "title: x\ntags: [a]"),
        _ => panic!(),
    }
    let d = parse_checked("a\n\n---\n\nb\n");
    assert_eq!(kinds(&d), ["p", "rule", "p"]);
}

#[test]
fn inline_styles() {
    let d = parse_checked(
        "a **b** *c* ~~d~~ `e` ==f== <u>g</u> <sub>h</sub> <sup>i</sup> <kbd>j</kbd> <mark>k</mark> <s>l</s> <i>m</i> <em>n</em> <strong>o</strong> <code>p</code>\n",
    );
    let i = para(&d, 0);
    assert_eq!(styles_of(i, Style::BOLD), ["b", "o"]);
    assert_eq!(styles_of(i, Style::ITALIC), ["c", "m", "n"]);
    assert_eq!(styles_of(i, Style::STRIKE), ["d", "l"]);
    assert_eq!(styles_of(i, Style::CODE), ["e", "p"]);
    assert_eq!(styles_of(i, Style::HIGHLIGHT), ["f", "k"]);
    assert_eq!(styles_of(i, Style::UNDERLINE), ["g"]);
    assert_eq!(styles_of(i, Style::SUB), ["h"]);
    assert_eq!(styles_of(i, Style::SUP), ["i"]);
    assert_eq!(styles_of(i, Style::KBD), ["j"]);
}

#[test]
fn nested_styles_combine() {
    let d = parse_checked("***both*** and **bold *and italic* more**\n");
    let i = para(&d, 0);
    assert_eq!(
        styles_of(i, Style::BOLD | Style::ITALIC),
        ["both", "and italic"]
    );
    assert_eq!(
        styles_of(i, Style::BOLD),
        ["both", "bold ", "and italic", " more"]
    );
}

#[test]
fn breaks() {
    let d = parse_checked("soft\nbreak  \nhard\\\nslash<br>html<br/>x\n");
    let p = para(&d, 0);
    assert_eq!(p.text, "soft\nbreak\nhard\nslash\nhtml\nx");
    let soft: Vec<_> = p
        .spans
        .iter()
        .filter(|s| s.style.contains(Style::SOFT_BREAK))
        .map(|s| s.range.clone())
        .collect();
    assert_eq!(soft, [std::ops::Range { start: 4, end: 5 }]);
}

#[test]
fn html_inline_rules() {
    let d = parse_checked(
        "a <span class=x>keep</span> <!-- gone --> <unknown>inner</unknown> <a href=\"http://q\">lnk</a> <img src=\"p.png\" alt=\"A\"> end\n",
    );
    let i = para(&d, 0);
    assert!(i.text.starts_with("a keep  inner lnk "), "{:?}", i.text);
    assert_eq!(i.links.len(), 1);
    assert_eq!(i.links[0].target, LinkTarget::Url("http://q".into()));
    assert_eq!(i.objects.len(), 1);
    assert!(
        matches!(&i.objects[0].kind, ObjectKind::Image { src, alt, wiki: false, .. } if src == "p.png" && alt == "A")
    );
}

#[test]
fn links_images_autolinks() {
    let d = parse_checked(
        "[t](http://a \"T\") ![alt *x*](i.png \"it\") https://b.c/d me@x.org <http://z.y> [ref][r]\n\n[r]: http://ref \"RT\"\n",
    );
    let i = para(&d, 0);
    assert_eq!(
        i.links[0],
        Link {
            target: LinkTarget::Url("http://a".into()),
            title: Some("T".into())
        }
    );
    assert_eq!(
        i.objects[0].kind,
        ObjectKind::Image {
            src: "i.png".into(),
            alt: "alt x".into(),
            title: Some("it".into()),
            wiki: false,
            size: None
        }
    );
    let urls: Vec<_> = i
        .links
        .iter()
        .filter_map(|l| match &l.target {
            LinkTarget::Url(u) => Some(u.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        urls,
        [
            "http://a",
            "https://b.c/d",
            "mailto:me@x.org",
            "http://z.y",
            "http://ref"
        ]
    );
    assert_eq!(i.links.last().unwrap().title.as_deref(), Some("RT"));
}

#[test]
fn image_in_link_stays_inline() {
    let d = parse_checked("[![badge](b.svg)](http://x)\n");
    assert_eq!(kinds(&d), ["p"]);
    let i = para(&d, 0);
    assert_eq!(i.objects.len(), 1);
    assert!(i.spans.iter().any(|s| s.link.is_some()));
}

#[test]
fn image_blocks() {
    let d = parse_checked(
        "![alt](a.png \"T\")\n\n![[b.PNG]]\n\n![[c.png|300]]\n\n![[Note]]\n\n![[Note#Head]]\n\nx ![[d.png]] y\n",
    );
    assert_eq!(kinds(&d), ["img", "img", "img", "embed", "embed", "p"]);
    assert_eq!(
        d.blocks[0].kind,
        BlockKind::Image {
            src: "a.png".into(),
            alt: "alt".into(),
            title: Some("T".into()),
            wiki: false,
            size: None
        }
    );
    assert_eq!(
        d.blocks[1].kind,
        BlockKind::Image {
            src: "b.PNG".into(),
            alt: "".into(),
            title: None,
            wiki: true,
            size: None
        }
    );
    assert!(
        matches!(&d.blocks[2].kind, BlockKind::Image { src, alt, wiki: true, size: Some(ImageSize { width: Width::Px(300), height: None }), .. } if src == "c.png" && alt.is_empty())
    );
    assert_eq!(
        d.blocks[3].kind,
        BlockKind::Embed {
            target: "Note".into()
        }
    );
    assert_eq!(
        d.blocks[4].kind,
        BlockKind::Embed {
            target: "Note#Head".into()
        }
    );
    assert!(
        matches!(&para(&d, 5).objects[0].kind, ObjectKind::Image { src, wiki: true, .. } if src == "d.png")
    );
}

#[test]
fn html_images_take_a_height_alone_and_a_share_of_the_column() {
    let d = parse_checked(
        "<img src=\"a.png\" height=\"60\">\n\n<img src=\"b.png\" width=\"50%\">\n\n<img src=\"c.png\" width=\"2em\">\n\n<img src=\"d.png\" width=\"ü%\" height=\"0\">\n",
    );
    let got: Vec<_> = d
        .blocks
        .iter()
        .map(|b| match &b.kind {
            BlockKind::Image { size, .. } => size.map(|s| (s.width, s.height)),
            k => panic!("{k:?}"),
        })
        .collect();
    assert_eq!(
        got,
        [
            Some((Width::Auto, Some(60))),
            Some((Width::Percent(50), None)),
            None,
            None
        ]
    );
}

#[test]
fn image_sizes() {
    let d = parse_checked(
        "![[a.png|300x200]]\n\n![cat|240](b.png)\n\n![a|b](c.png)\n\n<img src=\"d.png\" width=\"120px\" height=\"60\">\n\nx ![|50](e.png) <img src=\"f.png\" width=\"70\"> ![[g.png|caption]]\n",
    );
    let size = |kind: &ObjectKind| match kind {
        ObjectKind::Image { alt, size, .. } => (alt.clone(), *size),
        _ => unreachable!(),
    };
    let sz = |width, height| {
        Some(ImageSize {
            width: Width::Px(width),
            height,
        })
    };
    let block = |i: usize| match &d.blocks[i].kind {
        BlockKind::Image { alt, size, .. } => (alt.clone(), *size),
        k => panic!("{k:?}"),
    };
    assert_eq!(block(0), (String::new(), sz(300, Some(200))));
    assert_eq!(block(1), ("cat".into(), sz(240, None)));
    assert_eq!(block(2), ("a|b".into(), None));
    let objs: Vec<_> = d
        .blocks
        .iter()
        .filter_map(|b| match &b.kind {
            BlockKind::Paragraph(i) => Some(i.objects.iter().map(|o| size(&o.kind))),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(
        objs,
        [
            (String::new(), sz(50, None)),
            (String::new(), sz(70, None)),
            ("caption".into(), None)
        ]
    );
    let html = d.blocks.iter().find_map(|b| match &b.kind {
        BlockKind::Image { src, size, .. } if src == "d.png" => Some(*size),
        BlockKind::Paragraph(i) => i.objects.iter().find_map(|o| match &o.kind {
            ObjectKind::Image { src, size, .. } if src == "d.png" => Some(*size),
            _ => None,
        }),
        _ => None,
    });
    assert_eq!(html, Some(sz(120, Some(60))));
}

#[test]
fn wikilinks() {
    let d = parse_checked(
        "[[Note]] [[Note|Alias]] [[Note#Head]] [[#Only]] [[Note#^blk]] [[A#B|shown]]\n",
    );
    let i = para(&d, 0);
    let w: Vec<_> = i
        .links
        .iter()
        .map(|l| match &l.target {
            LinkTarget::Wiki {
                note,
                heading,
                block,
            } => (note.as_str(), heading.as_deref(), block.as_deref()),
            t => panic!("{t:?}"),
        })
        .collect();
    assert_eq!(
        w,
        [
            ("Note", None, None),
            ("Note", None, None),
            ("Note", Some("Head"), None),
            ("", Some("Only"), None),
            ("Note", None, Some("blk")),
            ("A", Some("B"), None)
        ]
    );
    assert_eq!(i.text, "Note Alias Note > Head Only Note shown");
}

#[test]
fn obsidian_comments_removed() {
    let d = parse_checked("keep %%hidden%% this\n\n%%\nblock\ncomment\n%%\n\nafter\n\n%%only%%\n");
    assert_eq!(kinds(&d), ["p", "p"]);
    assert_eq!(para(&d, 0).text, "keep  this");
    assert_eq!(para(&d, 1).text, "after");
}

#[test]
fn tags() {
    let d = parse_checked(
        "#one and #two/sub and a#not and #2024 and `#code` and [x](#frag) #é日 end #tag-x_y.\n",
    );
    let i = para(&d, 0);
    assert_eq!(
        styles_of(i, Style::TAG),
        ["#one", "#two/sub", "#é日", "#tag-x_y"]
    );
    let tags: Vec<_> = i
        .links
        .iter()
        .filter_map(|l| match &l.target {
            LinkTarget::Tag(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(tags, ["one", "two/sub", "é日", "tag-x_y"]);
    let d = parse_checked("#start of line\n\n# Head #h\n");
    assert_eq!(styles_of(para(&d, 0), Style::TAG), ["#start"]);
    match &d.blocks[1].kind {
        BlockKind::Heading { content, .. } => assert_eq!(styles_of(content, Style::TAG), ["#h"]),
        k => panic!("{k:?}"),
    }
}

#[test]
fn block_id_is_dim() {
    let d = parse_checked("A sentence. ^abc-12\n\n^only\n\nno ^caret in middle here\n");
    assert_eq!(styles_of(para(&d, 0), Style::DIM), ["^abc-12"]);
    assert_eq!(styles_of(para(&d, 1), Style::DIM), ["^only"]);
    assert!(styles_of(para(&d, 2), Style::DIM).is_empty());
}

#[test]
fn footnotes() {
    let d = parse_checked(
        "Text[^a] and[^b].\n\n[^a]: First\n    continued\n\n[^b]: Second\n\n    Para two\n",
    );
    let i = para(&d, 0);
    assert_eq!(i.text, "Text[1] and[2].");
    assert_eq!(styles_of(i, Style::SUP), ["[1]", "[2]"]);
    assert_eq!(i.links[0].target, LinkTarget::Footnote("a".into()));
    assert_eq!(i.links[1].target, LinkTarget::Footnote("b".into()));
    let fn_blocks: Vec<_> = d
        .blocks
        .iter()
        .filter(|b| {
            b.containers
                .iter()
                .any(|c| matches!(&c.kind, ContainerKind::Footnote { .. }))
        })
        .collect();
    assert_eq!(fn_blocks.len(), 3);
    assert!(
        matches!(&fn_blocks[0].containers[0].kind, ContainerKind::Footnote { label, .. } if label == "a")
    );
    assert!(fn_blocks[1].containers[0].first);
    assert!(!fn_blocks[2].containers[0].first);
    assert_eq!(fn_blocks[1].containers[0].id, fn_blocks[2].containers[0].id);
    let d = parse_checked("lonely[^zz] ref\n");
    assert_eq!(para(&d, 0).text, "lonely[^zz] ref");
}

#[test]
fn emoji_shortcodes() {
    let d = parse_checked("go :rocket: and :+1: not :nonexistent:\n");
    assert_eq!(para(&d, 0).text, "go 🚀 and 👍 not :nonexistent:");
}

#[test]
fn math() {
    let d = parse_checked(
        "inline $a+b$ and $$c$$ here\n\n$$\nx^2\n$$\n\n$$y$$\n\n```math\ne=mc^2\n```\n\ncost $5 and $6\n",
    );
    assert_eq!(kinds(&d), ["p", "math", "math", "math", "p"]);
    let i = para(&d, 0);
    assert_eq!(i.objects.len(), 2);
    assert_eq!(
        i.objects[0].kind,
        ObjectKind::Math {
            source: "a+b".into()
        }
    );
    assert_eq!(i.objects[1].kind, ObjectKind::Math { source: "c".into() });
    assert_eq!(i.text, "inline \u{FFFC} and \u{FFFC} here");
    assert_eq!(
        d.blocks[1].kind,
        BlockKind::Math {
            source: "x^2".into()
        }
    );
    assert_eq!(d.blocks[1].lines, 2..5);
    assert_eq!(d.blocks[2].kind, BlockKind::Math { source: "y".into() });
    assert_eq!(
        d.blocks[3].kind,
        BlockKind::Math {
            source: "e=mc^2".into()
        }
    );
    assert!(para(&d, 4).objects.is_empty());
}

#[test]
fn code_blocks() {
    let d = parse_checked(
        "```Rust ignore\nfn x() {}\n```\n\n```typst\n#x\n```\n\n```typ\n#y\n```\n\n    indented\n    two\n\n~~~\nunclosed\n",
    );
    assert_eq!(kinds(&d), ["code", "typst", "code", "code", "code"]);
    assert_eq!(
        d.blocks[0].kind,
        BlockKind::Code {
            lang: "rust".into(),
            text: "fn x() {}".into()
        }
    );
    assert_eq!(
        d.blocks[1].kind,
        BlockKind::Typst {
            source: "#x".into()
        }
    );
    assert_eq!(
        d.blocks[2].kind,
        BlockKind::Code {
            lang: "typ".into(),
            text: "#y".into()
        }
    );
    assert_eq!(
        d.blocks[3].kind,
        BlockKind::Code {
            lang: "".into(),
            text: "indented\ntwo".into()
        }
    );
    assert_eq!(
        d.blocks[4].kind,
        BlockKind::Code {
            lang: "".into(),
            text: "unclosed".into()
        }
    );
    assert_eq!(d.blocks[0].lines, 0..3);
    assert_eq!(d.blocks[4].lines, 15..17);
}

#[test]
fn tables() {
    let d =
        parse_checked("| a | `b` |  c |\n|:--|:-:|--:|\n| 1 | **2** | [[N]] |\n| x |\n\nafter\n");
    match &d.blocks[0].kind {
        BlockKind::Table {
            aligns,
            header,
            rows,
            ..
        } => {
            assert_eq!(aligns, &[Align::Left, Align::Center, Align::Right]);
            assert_eq!(header.len(), 3);
            assert_eq!(header[1].spans[0].style, Style::CODE);
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0][1].spans[0].style, Style::BOLD);
            assert!(matches!(
                rows[0][2].links[0].target,
                LinkTarget::Wiki { .. }
            ));
        }
        k => panic!("{k:?}"),
    }
    assert_eq!(d.blocks[0].lines, 0..4);
    assert_eq!(d.blocks[1].lines, 5..6);
}

#[test]
fn lists_flatten() {
    let t = "- a\n  - b\n    more\n\n    para\n- c\n\n1. x\n2. y\n";
    let d = parse_checked(t);
    assert_eq!(kinds(&d), ["p", "p", "p", "p", "p", "p"]);
    assert_eq!(d.blocks[0].containers.len(), 1);
    assert!(d.blocks[0].containers[0].first);
    assert_eq!(d.blocks[1].containers.len(), 2);
    assert!(d.blocks[1].containers[1].first);
    assert!(!d.blocks[1].containers[0].first);
    assert_eq!(d.blocks[1].containers[0].id, d.blocks[0].containers[0].id);
    assert_eq!(d.blocks[2].containers[1].id, d.blocks[1].containers[1].id);
    assert!(!d.blocks[2].containers[1].first);
    assert_ne!(d.blocks[3].containers[0].id, d.blocks[0].containers[0].id);
    let nums: Vec<_> = d.blocks[4..]
        .iter()
        .map(|b| match &b.containers[0].kind {
            ContainerKind::ListItem { ordered, .. } => *ordered,
            _ => panic!(),
        })
        .collect();
    assert_eq!(nums, [Some(1), Some(2)]);
    assert_eq!(d.blocks[1].spacing, Spacing::Tight);
    assert_eq!(d.blocks[2].spacing, Spacing::Normal);
    let d = parse_checked("- a\n- b\n- c\n");
    assert_eq!(d.blocks[0].spacing, Spacing::None);
    assert_eq!(d.blocks[1].spacing, Spacing::Tight);
    assert_eq!(d.blocks[2].spacing, Spacing::Tight);
}

#[test]
fn ordered_start_number() {
    let d = parse_checked("7. a\n8. b\n");
    let n: Vec<_> = d
        .blocks
        .iter()
        .map(|b| match &b.containers[0].kind {
            ContainerKind::ListItem { ordered, .. } => *ordered,
            _ => None,
        })
        .collect();
    assert_eq!(n, [Some(7), Some(8)]);
}

#[test]
fn task_items() {
    let t = "- [ ] open\n- [x] done\n  > - [X] quoted é\n1. [ ] ordered\n";
    let d = parse_checked(t);
    let tasks: Vec<_> = d
        .blocks
        .iter()
        .flat_map(|b| b.containers.iter())
        .filter_map(|c| match &c.kind {
            ContainerKind::ListItem { task: Some(t), .. } if c.first => Some(*t),
            _ => None,
        })
        .collect();
    assert_eq!(tasks.len(), 4);
    assert_eq!(
        tasks[0],
        Task {
            checked: false,
            offset: 3
        }
    );
    assert_eq!(
        tasks[1],
        Task {
            checked: true,
            offset: 14
        }
    );
    assert!(tasks[2].checked);
    for t2 in &tasks {
        let c = t.as_bytes()[t2.offset as usize];
        assert!(
            matches!(c, b' ' | b'x' | b'X'),
            "offset {} -> {:?}",
            t2.offset,
            c as char
        );
    }
    assert_eq!(t.as_bytes()[tasks[2].offset as usize], b'X');
    let op = toggle_task(t, tasks[0].offset as usize).unwrap();
    assert_eq!(op.apply(t).lines().next().unwrap(), "- [x] open");
}

#[test]
fn quotes_and_alerts() {
    let d = parse_checked(
        "> a\n> > b\nlazy\n\n> [!NOTE]\n> n\n\n> [!warning] Careful!\n> w\n\n> [!faq]- Q?\n> a\n\n> [!TIP]\n\n> [!info]+\n> i\n",
    );
    assert_eq!(d.blocks[0].containers.len(), 1);
    assert_eq!(d.blocks[0].containers[0].kind, ContainerKind::Quote);
    assert_eq!(d.blocks[1].containers.len(), 2);
    assert_eq!(para(&d, 1).text, "b\nlazy");
    assert_eq!(
        d.blocks[2].containers[0].kind,
        ContainerKind::Alert {
            kind: AlertKind::Note,
            title: None,
            folded: None
        }
    );
    assert_eq!(
        d.blocks[3].containers[0].kind,
        ContainerKind::Alert {
            kind: AlertKind::Warning,
            title: Some("Careful!".into()),
            folded: None
        }
    );
    assert_eq!(
        d.blocks[4].containers[0].kind,
        ContainerKind::Alert {
            kind: AlertKind::Other("faq".into()),
            title: Some("Q?".into()),
            folded: Some(true)
        }
    );
    assert_eq!(
        d.blocks[5].containers[0].kind,
        ContainerKind::Alert {
            kind: AlertKind::Tip,
            title: None,
            folded: None
        }
    );
    assert!(para(&d, 5).text.is_empty());
    assert_eq!(
        d.blocks[6].containers[0].kind,
        ContainerKind::Alert {
            kind: AlertKind::Other("info".into()),
            title: None,
            folded: Some(false)
        }
    );
}

#[test]
fn empty_list_items_are_kept() {
    let d = parse_checked("- \n- x\n");
    assert_eq!(d.blocks.len(), 2);
    assert!(para(&d, 0).is_empty());
}

#[test]
fn empty_sub_bullet_is_not_a_setext_heading() {
    let d = parse_checked("- item\n  -\n- next\n");
    assert_eq!(kinds(&d), ["p", "p", "p"], "{d:#?}");
    assert_eq!(para(&d, 0).text, "item");
    assert!(para(&d, 1).is_empty());
    let lines: Vec<_> = d.blocks.iter().map(|b| b.lines.clone()).collect();
    assert_eq!(lines, [0..1, 1..2, 2..3]);
    let depth: Vec<_> = d.blocks.iter().map(|b| b.containers.len()).collect();
    assert_eq!(depth, [1, 2, 1]);
    assert_eq!(d.blocks[1].containers[0].id, d.blocks[0].containers[0].id);
    assert!(d.blocks[1].containers[1].first);
    assert!(matches!(
        d.blocks[1].containers[1].kind,
        ContainerKind::ListItem {
            ordered: None,
            bullet: b'-',
            digits: 0,
            task: None
        }
    ));
    assert_eq!(d.outline().count(), 0);

    let d = parse_checked("1. a\n   b\n   - \n");
    assert_eq!(kinds(&d), ["p", "p"], "{d:#?}");
    assert_eq!(para(&d, 0).text, "a\nb");
    assert_eq!(d.blocks[0].lines, 0..2);
    assert_eq!(d.blocks[1].lines, 2..3);

    for (marker, ordered) in [("*", None), ("+", None), ("1.", Some(1)), ("1)", Some(1))] {
        let d = parse_checked(&format!("- item\n  text\n  {marker} \n- next\n"));
        assert_eq!(kinds(&d), ["p", "p", "p"], "{d:#?}");
        assert_eq!(para(&d, 0).text, "item\ntext");
        assert_eq!(d.blocks[0].lines, 0..2);
        assert!(para(&d, 1).is_empty());
        assert_eq!(d.blocks[1].lines, 2..3);
        assert_eq!(d.blocks[1].containers.len(), 2);
        assert!(matches!(
            d.blocks[1].containers[1].kind,
            ContainerKind::ListItem { ordered: o, bullet, .. }
                if o == ordered && bullet == ordered.map_or(marker.as_bytes()[0], |_| 0)
        ));
    }
    for t in [
        "item\n*\n",
        "- item\n  2 *\n",
        "- item\n  \\*\n",
        "- in\n  1986.\n",
    ] {
        assert_eq!(kinds(&parse_checked(t)), ["p"], "{t:?}");
    }

    assert_eq!(kinds(&parse_checked("item\n-\n")), ["h"]);
    assert_eq!(kinds(&parse_checked("- item\n  ===\n")), ["h"]);
    assert_eq!(kinds(&parse_checked("- item\n  ---\n")), ["h"]);
    assert_eq!(kinds(&parse_checked("> item\n> -\n")), ["h"]);
}

#[test]
fn html_blocks() {
    let t = "<details>\n<summary>Click</summary>\n\nhidden\n\n</details>\n\n<div align=\"center\">\n<img src=\"logo.png\" alt=\"Logo\">\n</div>\n\n<!-- c -->\n\n<p align=\"center\">\n  <a href=\"http://x\"><img src=\"b.svg\"></a>\n  <b>bold</b> text\n</p>\n\n<table><tr><td>x</td></tr></table>\n\n<h2 align=center>Title</h2>\n\n<hr>\n\n<br>\n";
    let d = parse_checked(t);
    assert_eq!(kinds(&d), ["p", "img", "p", "table", "h", "rule"], "{d:#?}");
    assert_eq!(para(&d, 0).text, "hidden");
    assert!(matches!(
        &d.blocks[0].containers[0].kind,
        ContainerKind::Alert { title: Some(t), folded: Some(true), .. } if t == "Click"
    ));
    assert!(
        matches!(&d.blocks[1].kind, BlockKind::Image { src, alt, .. } if src == "logo.png" && alt == "Logo")
    );
    let i = para(&d, 2);
    assert_eq!(i.objects.len(), 1);
    assert!(i.text.ends_with("bold text"), "{:?}", i.text);
    assert_eq!(styles_of(i, Style::BOLD), ["bold"]);
    assert!(
        matches!(&d.blocks[3].kind, BlockKind::Table { header, rows, .. } if header.is_empty() && rows[0][0].text == "x")
    );
    match &d.blocks[4].kind {
        BlockKind::Heading {
            level,
            content,
            slug,
        } => {
            assert_eq!(
                (*level, content.text.as_str(), slug.as_str()),
                (2, "Title", "title")
            );
        }
        k => panic!("{k:?}"),
    }
}

#[test]
fn html_block_summary_line_range() {
    let d = parse_checked("<details>\n<summary>S</summary>\n</details>\n");
    assert_eq!(kinds(&d), ["p"]);
    assert_eq!(d.blocks[0].lines, 0..1);
    assert!(matches!(
        &d.blocks[0].containers[0].kind,
        ContainerKind::Alert { title: Some(t), .. } if t == "S"
    ));
}

#[test]
fn line_ranges_tricky() {
    let t = "- a\n  - b\n    > q\n    > r\n\n    ```\n    c\n    ```\n  lazy\n- d\n\ntext\nlazy\n> q1\nlazy q\n\nSetext\n---\n\n|a|b|\n|-|-|\n|1|2|\n\n<div>\n<span>x</span>\n</div>\npara\n";
    let d = parse_checked(t);
    let lines: Vec<&str> = t.split('\n').collect();
    let rng: Vec<(String, String)> = d
        .blocks
        .iter()
        .map(|b| {
            (
                lines[b.lines.start as usize].trim().to_string(),
                lines[b.lines.end as usize - 1].trim().to_string(),
            )
        })
        .collect();
    let expect = [
        ("- a", "- a"),
        ("- b", "- b"),
        ("> q", "> r"),
        ("```", "```"),
        ("lazy", "lazy"),
        ("- d", "- d"),
        ("text", "lazy"),
        ("> q1", "lazy q"),
        ("Setext", "---"),
        ("|a|b|", "|1|2|"),
        ("<span>x</span>", "<span>x</span>"),
        ("para", "para"),
    ];
    for (i, (a, b)) in rng.iter().enumerate() {
        assert_eq!((a.as_str(), b.as_str()), expect[i], "block {i}");
    }
}

#[test]
fn hashes_are_positional_free() {
    let a = parse_checked("para one\n\n- item *x*\n- [ ] task\n\n| a |\n|---|\n| b |\n");
    let b = parse_checked(
        "INSERTED\n\nlines\n\n\npara one\n\n- item *x*\n- [ ] task\n\n| a |\n|---|\n| b |\n",
    );
    let ha: Vec<u64> = a.blocks.iter().map(|b| b.hash).collect();
    let hb: Vec<u64> = b.blocks.iter().map(|b| b.hash).collect();
    assert_eq!(
        &hb[hb.len() - ha.len()..],
        &ha[..],
        "hashes must survive edits elsewhere"
    );
    let c = parse_checked("para two\n");
    assert_ne!(c.blocks[0].hash, ha[0]);
    let t1 = parse_checked("- [ ] x\n");
    let t2 = parse_checked("\n\n\n- [ ] x\n");
    let t3 = parse_checked("- [x] x\n");
    assert_eq!(t1.blocks[0].hash, t2.blocks[0].hash);
    assert_ne!(t1.blocks[0].hash, t3.blocks[0].hash);
    let q = parse_checked("> para one\n");
    assert_ne!(q.blocks[0].hash, ha[0]);
    let h1 = parse_checked("# Same\n");
    let h2 = parse_checked("# Same\n\n# Same\n");
    assert_eq!(h1.blocks[0].hash, h2.blocks[1].hash);
}

#[test]
fn container_ids_unique() {
    let d = parse_checked("- a\n- b\n\n> q\n\n> r\n");
    let mut ids: Vec<u32> = d
        .blocks
        .iter()
        .flat_map(|b| b.containers.iter().map(|c| c.id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 4);
}

#[test]
fn spacing_rules() {
    let d = parse_checked("# H\n\npara\n\npara2\n\n## H2\n\nafter\n");
    let s: Vec<_> = d.blocks.iter().map(|b| b.spacing).collect();
    assert_eq!(
        s,
        [
            Spacing::None,
            Spacing::Loose,
            Spacing::Normal,
            Spacing::Loose,
            Spacing::Loose
        ]
    );
}

#[test]
fn deep_nesting_does_not_overflow() {
    let t = format!("{}x\n", "> ".repeat(500));
    parse_checked(&t);
    let t = format!("{}x\n", "- ".repeat(200));
    parse_checked(&t);
    let t = format!("{}x{}\n", "*a ".repeat(3000), " b*".repeat(3000));
    parse_checked(&t);
    let t = format!("{}\n", "[".repeat(20000));
    parse_checked(&t);
}

#[test]
fn rich_prefixes_never_panic() {
    for (i, _) in RICH.char_indices() {
        let p = &RICH[..i];
        let d = parse(p);
        check_doc(p, &d);
    }
}

#[test]
fn byte_soup_never_panics() {
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let iters: usize = std::env::var("MD_FUZZ_ITERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1500);
    for n in 0..iters {
        let len = 1 + (rng.next() % 400) as usize;
        let s = soup(&mut rng, len);
        let d = parse(&s);
        check_doc(&s, &d);
        let _ = n;
    }
    for _ in 0..500 {
        let len = (rng.next() % 300) as usize;
        let s: String = (0..len).map(|_| (rng.next() % 128) as u8 as char).collect();
        let d = parse(&s);
        check_doc(&s, &d);
    }
}

#[test]
fn heading_slugs_join_soft_breaks_with_a_space_only() {
    let d = parse_checked("Two\nlines\n===\n\n# a<br>b\n");
    let slugs: Vec<_> = d
        .blocks
        .iter()
        .filter_map(|b| match &b.kind {
            BlockKind::Heading { slug, .. } => Some(slug.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(slugs, ["two-lines", "ab"]);
}

#[test]
fn embed_lines_split_paragraphs() {
    let d = parse_checked("![[x.typ]]\ntest\n");
    assert_eq!(kinds(&d), ["embed", "p"]);
    assert_eq!(d.blocks[0].lines, 0..1);
    assert_eq!(d.blocks[1].lines, 1..2);
    assert_eq!(para(&d, 1).text, "test");

    let d = parse_checked("above\n![[Note]]\n\nnext\n");
    assert_eq!(kinds(&d), ["p", "embed", "p"]);
    assert_eq!(para(&d, 0).text, "above");
    assert_eq!(d.blocks[1].lines, 1..2);

    let d = parse_checked("a\nb\n![[Note#Head]]\n![[Other]]\nc **d**\n");
    assert_eq!(kinds(&d), ["p", "embed", "embed", "p"]);
    assert_eq!(para(&d, 0).text, "a\nb");
    assert_eq!(d.blocks[0].lines, 0..2);
    assert_eq!(d.blocks[2].lines, 3..4);
    assert_eq!(d.blocks[3].lines, 4..5);
    assert_eq!(styles_of(para(&d, 3), Style::BOLD), ["d"]);

    let d = parse_checked("x ![[Note]]\ny ![[Other]] z\n");
    assert_eq!(kinds(&d), ["p"]);

    let d = parse_checked("![b](a.svg)\n![[c.png]]\ntext\n");
    assert_eq!(kinds(&d), ["p"]);

    let d = parse_checked("> ![[Note]]\n> quoted\n");
    assert_eq!(kinds(&d), ["embed", "p"]);
    assert_eq!(d.blocks[1].lines, 1..2);
    let d = parse_checked("`a\nb`\n![[N]]\nc\n");
    assert_eq!(kinds(&d), ["p", "embed", "p"]);
    let lines: Vec<_> = d.blocks.iter().map(|b| b.lines.clone()).collect();
    assert_eq!(lines, [0..2, 2..3, 3..4]);

    let d = parse_checked("- a\n  ![[N]]\n  b\n");
    let embed = d
        .blocks
        .iter()
        .find(|b| matches!(b.kind, BlockKind::Embed { .. }));
    assert_eq!(embed.map(|b| b.lines.clone()), Some(1..2));
}

fn long_paragraph(lines: usize, eol: &str) -> String {
    let mut s = String::from("# Head\n\n");
    for i in 0..lines {
        match i {
            63 => s.push_str("tail **bold"),
            64 => s.push_str("across** [li"),
            65 => s.push_str("nk](https://x.y) é😀 $a$"),
            _ => s.push_str(&format!("line {i} with some words é😀 to fill it up")),
        }
        s.push_str(eol);
    }
    s.push_str(eol);
    s.push_str("After.");
    s.push_str(eol);
    s
}

#[test]
fn a_long_paragraph_is_split_at_line_breaks() {
    for eol in ["\n", "\r\n"] {
        let text = long_paragraph(1000, eol);
        let d = parse(&text);
        if eol == "\n" {
            check_doc(&text, &d);
        }
        let chunks: Vec<usize> = (1..d.blocks.len() - 1).collect();
        assert!(chunks.len() > 10, "{eol:?}: {} blocks", d.blocks.len());
        let joined = chunks
            .iter()
            .map(|&i| para(&d, i).text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(joined.matches('\n').count(), 999, "{eol:?}");
        assert!(!joined.contains('\r'));
        assert!(
            joined.starts_with("line 0 with")
                && joined.ends_with("line 999 with some words é😀 to fill it up")
        );
        for (k, &i) in chunks.iter().enumerate() {
            let b = &d.blocks[i];
            check_inlines(para(&d, i));
            assert_eq!(b.lines.start, 2 + 64 * k as u32, "{eol:?} chunk {k}");
            assert_eq!(b.spacing == Spacing::None, k > 0, "{eol:?} chunk {k}");
            assert!(!para(&d, i).text.starts_with('\n') && !para(&d, i).text.ends_with('\n'));
        }
        assert_eq!(d.blocks[chunks[chunks.len() - 1]].lines.end, 1002);
        let second = para(&d, chunks[1]);
        assert_eq!(styles_of(para(&d, chunks[0]), Style::BOLD), ["bold"]);
        assert_eq!(styles_of(second, Style::BOLD)[0], "across");
        let l = second.spans.iter().find_map(|s| s.link).expect("link span");
        assert_eq!(
            second.links[l as usize].target,
            LinkTarget::Url("https://x.y".into())
        );
        assert_eq!(second.objects.len(), 1);
        assert_eq!(
            &second.text[second.objects[0].at as usize..][..3],
            "\u{FFFC}"
        );
    }
}

#[test]
fn a_short_paragraph_and_a_long_one_in_a_list_item() {
    let d = parse_checked("a\nb\nc\n");
    assert_eq!(d.blocks.len(), 1);
    let mut text = String::from("- [ ] task\n");
    for i in 0..800 {
        text.push_str(&format!("  continued line {i} of the item text\n"));
    }
    let d = parse_checked(&text);
    assert!(d.blocks.len() > 3);
    for (k, b) in d.blocks.iter().enumerate() {
        assert_eq!(b.containers.len(), 1);
        assert_eq!(b.containers[0].first, k == 0);
        assert_eq!(b.containers[0].id, d.blocks[0].containers[0].id);
    }
}

#[test]
fn chunks_of_a_long_paragraph_start_on_their_source_line() {
    let mut text = String::from("Start `code\nspan` here\n");
    for i in 0..1000 {
        text.push_str(&format!("line {i:04} with some words to fill it\n"));
    }
    for i in 0..10 {
        text.push_str(&format!(
            "multi `code\nspan {i}` and <span\ntitle=\"x\">html</span> $a\nb$\n"
        ));
    }
    for i in 1000..2000 {
        text.push_str(&format!("line {i:04} with some words to fill it\n"));
    }
    let src: Vec<&str> = text.lines().collect();
    let d = parse_checked(&text);
    assert!(d.blocks.len() > 20, "{} blocks", d.blocks.len());
    assert_eq!(d.blocks[d.blocks.len() - 1].lines.end as usize, src.len());
    for (k, b) in d.blocks.iter().enumerate().skip(1) {
        let head: String = para(&d, k).text.chars().take(9).collect();
        assert!(
            src[b.lines.start as usize].starts_with(&head),
            "block {k} at line {} starts with {head:?}",
            b.lines.start
        );
    }
}

#[test]
fn a_huge_single_line_is_cut_after_spaces_outside_code() {
    let mut line = String::new();
    let mut i = 0;
    while line.len() < 300_000 {
        line.push_str(&format!("word{i} `code span {i}` é😀 "));
        i += 1;
    }
    let line = line.trim_end();
    let text = format!("Intro\n\n{line}\n\nAfter\n");
    let d = parse_checked(&text);
    let chunks: Vec<usize> = (1..d.blocks.len() - 1).collect();
    assert!(chunks.len() > 30, "{} blocks", d.blocks.len());
    let joined: String = chunks.iter().map(|&i| para(&d, i).text.as_str()).collect();
    assert_eq!(joined, line.replace('`', ""));
    for (k, &i) in chunks.iter().enumerate() {
        let (b, p) = (&d.blocks[i], para(&d, i));
        check_inlines(p);
        assert_eq!(b.lines, 2..3, "chunk {k}");
        assert_eq!(b.spacing == Spacing::None, k > 0, "chunk {k}");
        assert!(
            p.text.len() <= 8 * 1024,
            "chunk {k}: {} bytes",
            p.text.len()
        );
        if k + 1 < chunks.len() {
            assert!(p.text.ends_with(' '), "chunk {k}");
            let last = p.spans.last().map(|s| s.style);
            assert_eq!(last, Some(Style::EMPTY), "chunk {k} ends in {last:?}");
        }
    }
}

#[test]
fn a_huge_line_inside_a_paragraph_keeps_the_lines_around_it() {
    let long: String = (0..20_000).map(|i| format!("w{i} ")).collect();
    let mut text = String::from("- item\n");
    for i in 0..100 {
        text.push_str(&format!("  line {i}\n"));
    }
    text.push_str(&format!("  {}\n", long.trim_end()));
    for i in 0..100 {
        text.push_str(&format!("  tail {i}\n"));
    }
    let src: Vec<&str> = text.lines().collect();
    let d = parse_checked(&text);
    assert!(d.blocks.len() > 10);
    let on_long = d.blocks.iter().filter(|b| b.lines == (101..102)).count();
    assert!(on_long > 5, "{on_long} chunks on the long line only");
    for (k, b) in d.blocks.iter().enumerate() {
        assert_eq!(b.containers[0].first, k == 0);
        let head: String = para(&d, k).text.chars().take(4).collect();
        let first = src[b.lines.start as usize].trim_start();
        assert!(
            k == 0 || first.starts_with(&head) || b.lines.start == 101,
            "block {k} at {:?} starts with {head:?}",
            b.lines
        );
    }
    assert_eq!(d.blocks[d.blocks.len() - 1].lines.end as usize, src.len());
}

#[test]
fn chunks_cut_at_a_break_cover_every_source_line() {
    let mut text = String::new();
    for i in 0..2000 {
        text.push_str(&format!(
            "line {i:05} with some words and `a code\nspan` across lines\n"
        ));
    }
    let d = parse_checked(&text);
    assert!(d.blocks.len() > 20, "{} blocks", d.blocks.len());
    assert_eq!(d.blocks[0].lines.start, 0);
    for k in 0..d.blocks.len() - 1 {
        let (b, n) = (&d.blocks[k], &d.blocks[k + 1]);
        assert!(!n.continues_line_of(b), "block {k}");
        assert_eq!(b.lines.end, n.lines.start, "block {k}");
    }
    assert_eq!(d.blocks[d.blocks.len() - 1].lines.end, d.line_count - 1);
}

fn check_cols(text: &str, d: &Document) -> usize {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut cut = 0;
    for k in 1..d.blocks.len() {
        let (p, b) = (&d.blocks[k - 1], &d.blocks[k]);
        if !b.continues_line_of(p) {
            assert_eq!(b.col, 0, "block {k}");
            continue;
        }
        cut += 1;
        let line = lines[b.lines.start as usize];
        let at = line.get(b.col as usize..).expect("col inside the line");
        let head: String = para(d, k).text.chars().take(1).collect();
        let shown = [
            ("[[", "N"),
            (":smile:", "😄"),
            ("&copy;", "©"),
            ("**", ""),
            ("`", ""),
        ]
        .iter()
        .find_map(|(src, pre)| {
            at.strip_prefix(src)
                .map(|rest| format!("{pre}{rest}").starts_with(&head))
        });
        assert!(
            shown.unwrap_or_else(|| at.starts_with(&head)),
            "block {k} line {} col {} shows {head:?} but source has {:?}",
            b.lines.start,
            b.col,
            &at[..at.len().min(20)]
        );
        if p.lines.start == b.lines.start {
            assert!(p.col < b.col, "block {k}");
        }
    }
    cut
}

#[test]
fn chunks_cut_inside_a_line_record_their_source_column() {
    let mut line = String::new();
    let mut i = 0;
    while line.len() < 300_000 {
        line.push_str(&format!(
            "w{i} [[Note#Sec]] :smile: &copy; a\\*b x&#32;y `c {i}` **bold {i}** "
        ));
        i += 1;
    }
    let text = format!("Intro\n\n- {}\n", line.trim_end());
    let d = parse_checked(&text);
    assert!(check_cols(&text, &d) > 30);
    assert!(d.blocks.iter().skip(1).all(|b| b.lines == (2..3)));
}

#[test]
fn chunks_of_a_huge_line_after_a_code_span_across_lines_take_its_line() {
    let words: String = (0..40_000).map(|i| format!("w{i} ")).collect();
    let text = format!("Intro `x\ny` {}\n", words.trim_end());
    let d = parse_checked(&text);
    assert!(check_cols(&text, &d) > 30);
    assert_eq!(d.blocks[0].lines, 0..2);
    assert!(d.blocks.iter().skip(1).all(|b| b.lines == (1..2)));
}

#[test]
fn a_huge_code_span_and_a_huge_url_are_cut_too() {
    let code = "x".repeat(100_000);
    let url = format!("https://example.com/{}", "a".repeat(100_000));
    let text = format!("start `{code}` and {url} end\n");
    let d = parse_checked(&text);
    assert!(check_cols(&text, &d) > 40, "{} blocks", d.blocks.len());
    for k in 0..d.blocks.len() {
        assert!(para(&d, k).text.len() <= 8 * 1024, "block {k}");
    }
}

fn cut_cols(text: &str) -> Vec<u32> {
    let d = parse_checked(text);
    (1..d.blocks.len())
        .filter(|&k| d.blocks[k].continues_line_of(&d.blocks[k - 1]))
        .map(|k| d.blocks[k].col)
        .collect()
}

#[test]
fn entities_and_escapes_at_a_cut_give_the_exact_column_or_no_cut() {
    let x = |n: usize| "x".repeat(n);
    let after_space = format!("{}&amp;&#32;z{}", x(4096), " y".repeat(20_000));
    assert!(
        cut_cols(&after_space)
            .iter()
            .all(|&c| c == 4106 || c > 4106 + 4096)
    );
    for odd in ["&lt;\\*", "&amp;amp;", "&#38;#38;", "&AMP;AMP;", "&fjlig;j"] {
        let text = format!("{}{odd}{}", x(4095), "y".repeat(30_000));
        let cols = cut_cols(&text);
        let right = 4095 + odd.len() as u32;
        assert!(
            cols.iter().all(|&c| c == right || c > 4095 + 4096),
            "{odd}: {cols:?}, right is {right}"
        );
    }
    let mut nodes = format!("a {}", x(4000));
    nodes.push_str(&"&nGg; b ".repeat(3000));
    let text = format!("{nodes}\n");
    let d = parse_checked(&text);
    let mut cuts = 0;
    for k in 1..d.blocks.len() {
        let (b, c) = (&d.blocks[k], d.blocks[k].col as usize);
        if !b.continues_line_of(&d.blocks[k - 1]) {
            continue;
        }
        cuts += 1;
        let at = &nodes[c..];
        let plain = para(&d, k).text.starts_with('b');
        assert!(nodes[..c].ends_with(' '), "col {c}");
        assert_eq!(at.starts_with('b'), plain, "col {c}");
        assert_eq!(at.starts_with("&nGg;"), !plain, "col {c}");
    }
    assert!(cuts > 3);
}

#[test]
fn a_padded_code_span_is_cut_at_exact_columns() {
    let text = format!("start ` {} ` end\n", "x".repeat(100_000));
    let cols: Vec<u32> = cut_cols(&text)
        .into_iter()
        .filter(|&c| c < 100_008)
        .collect();
    assert!(cols.len() > 20);
    assert_eq!(cols[0], 4096 + 2);
    assert!(cols.windows(2).all(|w| w[1] == w[0] + 4096), "{cols:?}");
}

#[test]
fn blank_line_between_items_gives_paragraph_spacing() {
    use Spacing::{None as N, Normal as P, Tight as T};
    let cases: [(&str, &[Spacing]); 7] = [
        ("- a\n\n- b\n\n- c\n", &[N, P, P]),
        ("- a\n  - x\n\n- b\n", &[N, T, P]),
        ("* a\n\n* b\n", &[N, P]),
        ("1. a\n\n2. b\n3. c\n", &[N, P, T]),
        ("- a\n  - x\n  - y\n\n  - z\n- b\n", &[N, T, T, P, T]),
        ("- a\n- b\n", &[N, T]),
        ("+ a\n\n  more\n+ b\n", &[N, P, T]),
    ];
    for (src, want) in cases {
        let d = parse_checked(src);
        let got: Vec<_> = d.blocks.iter().map(|b| b.spacing).collect();
        assert_eq!(got, want, "{src:?}");
    }
}

#[test]
fn list_items_keep_their_bullet_char() {
    let d = parse_checked("- a\n\n* b\n\n+ c\n  * d\n\n1. e\n");
    let got: Vec<_> = d
        .blocks
        .iter()
        .map(|b| match b.containers.last().map(|c| &c.kind) {
            Some(ContainerKind::ListItem { bullet, .. }) => *bullet,
            _ => b'?',
        })
        .collect();
    assert_eq!(got, [b'-', b'*', b'+', b'*', 0]);
    assert_ne!(d.blocks[0].hash, parse_checked("* a\n").blocks[0].hash);
    let d = parse_checked("998. a\n999. b\n1000. c\n\n- x\n\n9. y\n");
    let digits: Vec<_> = d
        .blocks
        .iter()
        .map(|b| match b.containers[0].kind {
            ContainerKind::ListItem { digits, .. } => digits,
            _ => 99,
        })
        .collect();
    assert_eq!(digits, [4, 4, 4, 0, 1]);
}

#[test]
fn hand_written_paths_with_spaces_are_links_and_images() {
    let d = parse_checked(
        "![x](./assets/Datenmodell · Entitäten.png)\n\n![](a b.png \"my t\")\n\nsee [n](My Note.md#Part two) `[c](d e.md)` $a$\n\n```\n[c](d e.md)\n```\n\n[w](see this) x](a b.md) \\[y](a b.md)\n",
    );
    let img = |i: usize| match &d.blocks[i].kind {
        BlockKind::Image { src, title, .. } => (src.clone(), title.clone()),
        k => panic!("{k:?}"),
    };
    assert_eq!(img(0).0, "./assets/Datenmodell · Entitäten.png");
    assert_eq!(img(1), ("a b.png".into(), Some("my t".into())));
    let BlockKind::Paragraph(t) = &d.blocks[2].kind else {
        panic!("{:?}", d.blocks[2].kind)
    };
    assert_eq!(t.text, "see n [c](d e.md) \u{fffc}");
    assert!(
        matches!(&t.links[0].target, LinkTarget::Url(u) if u == "My Note.md#Part two"),
        "{:?}",
        t.links
    );
    let BlockKind::Code { text, .. } = &d.blocks[3].kind else {
        panic!("{:?}", d.blocks[3].kind)
    };
    assert_eq!(text.trim(), "[c](d e.md)");
    let BlockKind::Paragraph(t) = &d.blocks[4].kind else {
        panic!("{:?}", d.blocks[4].kind)
    };
    assert_eq!(t.text, "[w](see this) x](a b.md) [y](a b.md)");
}

#[test]
fn a_title_keeps_the_text_that_was_typed() {
    let typed = "see [x](c d.md) and $ a + b $";
    let d = parse_checked(&format!(
        "![](a.png \"{typed}\")\n\n[l](b.md \"{typed}\") ![](a.png \"{typed}\")\n"
    ));
    let BlockKind::Image { title, .. } = &d.blocks[0].kind else {
        panic!("{:?}", d.blocks[0].kind)
    };
    assert_eq!(title.as_deref(), Some(typed));
    let BlockKind::Paragraph(t) = &d.blocks[1].kind else {
        panic!("{:?}", d.blocks[1].kind)
    };
    assert_eq!(t.links[0].title.as_deref(), Some(typed));
    assert!(
        matches!(&t.objects[0].kind, ObjectKind::Image { title: Some(s), .. } if s == typed),
        "{:?}",
        t.objects
    );
}

#[test]
fn prose_after_a_reference_or_footnote_stays_text() {
    let d = parse_checked(
        "[foo](see also bar.md) a[^1](see a.txt) [x](approx. 3.5mm) [3](at 1.5GB) [sic](cf. p.12b)\n\n[foo]: https://x.org\n[^1]: note\n",
    );
    let BlockKind::Paragraph(t) = &d.blocks[0].kind else {
        panic!("{:?}", d.blocks[0].kind)
    };
    let targets: Vec<_> = t.links.iter().map(|l| &l.target).collect();
    assert_eq!(targets.len(), 2, "{targets:?}");
    assert_eq!(targets[0], &LinkTarget::Url("https://x.org".into()));
    assert!(matches!(targets[1], LinkTarget::Footnote(_)));
    assert!(t.text.contains("(see also bar.md)") && t.text.contains("(see a.txt)"));
}

#[test]
fn live_shows_an_image_whose_path_has_spaces() {
    let t = "![x](my pics/a b.png \"t\")\n";
    let mut h = IncrementalHighlighter::new();
    h.update(t);
    let got: Vec<_> = live::blocks(&h)
        .into_iter()
        .filter_map(|b| match b.kind {
            live::BlockKind::Image { src, .. } => Some(t[src].to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(got, ["my pics/a b.png"]);
}

#[test]
fn a_markdown_image_of_a_note_or_page_is_an_embed_like_the_wiki_form() {
    let d = parse_checked(
        "![](Note.md)\n\n![my alias](sub/My%20Note.md#Part%20two)\n\n![](<a b.md#^id>)\n\n![|300](../x.pdf#page=2)\n\n![](a b.typ)\n\ntext\n![](Note)\nmore ![](n.md) inline\n",
    );
    let got: Vec<_> = d
        .blocks
        .iter()
        .map(|b| match &b.kind {
            BlockKind::Embed { target } => target.as_str(),
            BlockKind::Paragraph(_) => "p",
            k => panic!("{k:?}"),
        })
        .collect();
    assert_eq!(
        got,
        [
            "./Note.md",
            "./sub/My Note.md#Part two|my alias",
            "./a b.md#^id",
            "../x.pdf#page=2|300",
            "./a b.typ",
            "p",
            "./Note",
            "p"
        ]
    );
    for t in [
        "![](a.png)",
        "![](https://x.org/a)",
        "![](data:image/png;base64,AA)",
        "![](a%23b.md)",
    ] {
        assert!(
            matches!(
                parse(t).blocks[0].kind,
                BlockKind::Image { wiki: false, .. }
            ),
            "{t}"
        );
    }
}

#[test]
fn live_shows_a_markdown_image_of_a_note_as_an_embed_box() {
    let t = "![](My%20Note.md#Part)\n![x](<a b.md>)\n![](n.md#^id)\n";
    let mut h = IncrementalHighlighter::new();
    h.update(t);
    let got: Vec<_> = live::blocks(&h)
        .into_iter()
        .map(|b| match b.kind {
            live::BlockKind::Embed {
                name,
                heading,
                wiki,
            } => (&t[name], heading.map(|h| &t[h]), wiki),
            k => panic!("{k:?}"),
        })
        .collect();
    assert_eq!(
        got,
        [
            ("My%20Note.md", Some("Part"), false),
            ("a b.md", None, false)
        ]
    );
}

#[test]
fn a_block_lookup_in_a_note_full_of_near_matches_ends_soon() {
    let text = format!("<!--\n{}-->\n", "x ^id\n".repeat(20_000));
    let t = std::time::Instant::now();
    assert_eq!(iron_sheets_md::model::block_line(&text, "id"), None);
    assert!(t.elapsed().as_secs() < 8, "{:?}", t.elapsed());
}

#[test]
fn block_lines_match_the_parsed_lookup() {
    let text = "---\na: 1\n---\n# T ^head\n\nSee [[#^para]]\n\n```\n\ncode ^para\n```\nfirst\nsecond ^para\n\n- one\n\n    two ^item\n\n> quoted ^q\n\n| a |\n|---|\n| b |\n\n^table\n\nmid ^mid\nof a paragraph\n";
    let doc = iron_sheets_md::parse(text);
    for id in ["head", "para", "item", "q", "table", "mid", "nope"] {
        let parsed = doc.find_block(id).map(|r| doc.blocks[r.start].lines.start);
        assert_eq!(iron_sheets_md::model::block_line(text, id), parsed, "{id}");
        assert_eq!(parsed.is_none(), matches!(id, "mid" | "nope"), "{id}");
    }
}

fn notes(d: &Document) -> Vec<(&str, Option<u32>)> {
    d.blocks
        .iter()
        .flat_map(|b| &b.containers)
        .filter(|c| c.first)
        .filter_map(|c| match &c.kind {
            ContainerKind::Footnote { label, number } => Some((label.as_str(), *number)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_footnote_carries_the_number_its_reference_shows() {
    let d = parse_checked(
        "[^early]: before its use\n\nOne[^Long-Name] two[^early] one[^long-name].\n\n[^long-name]: text\n\n[^unused]: nobody\n\n[^early]: twice\n",
    );
    assert_eq!(para(&d, 1).text, "One[1] two[2] one[1].");
    assert_eq!(
        notes(&d),
        [
            ("early", Some(2)),
            ("long-name", Some(1)),
            ("unused", None),
            ("early", None)
        ]
    );
}

#[test]
fn an_inline_footnote_is_numbered_and_listed_at_the_end() {
    let src =
        "A^[one *note*] b[^x].\n\n[^x]: named\n\n| a^[in a table] |\n|---|\n\n`^[code]` $x^[2]$\n";
    let d = parse_checked(src);
    assert_eq!(para(&d, 0).text, "A[1] b[2].");
    let shown: Vec<_> = notes(&d).into_iter().map(|n| n.1).collect();
    assert_eq!(shown, [Some(2), Some(1), Some(3)]);
    let n = d.blocks.len();
    assert_eq!(para(&d, n - 2).text, "one note");
    assert_eq!(para(&d, n - 1).text, "in a table");
    assert!(
        d.blocks
            .windows(2)
            .all(|w| w[0].lines.start <= w[1].lines.start)
    );
    let own = parse_checked("a[^__inline_1]\n\n[^__inline_1]: mine\n\nend\n");
    assert_eq!(own.blocks[1].lines, 2..3);
}

#[test]
fn a_heading_path_leads_to_the_heading_below_the_first() {
    let src = "# A\n\n## Notes\n\n# B\n\n## Notes\n\n# C# tips\n";
    let d = parse_checked(src);
    let titles = ["A", "Notes", "B", "Notes", "C# tips"];
    for (name, want) in [
        ("Notes", Some(1)),
        ("A#Notes", Some(1)),
        ("B#Notes", Some(3)),
        ("b # notes", Some(3)),
        ("C# tips", Some(4)),
        ("Notes#A", None),
        ("#", None),
        ("a#a#a#a#a#a#a", None),
    ] {
        assert_eq!(d.find_heading(name), want, "{name}");
        assert_eq!(
            iron_sheets_md::model::heading_index(&titles, name),
            want,
            "{name}"
        );
    }
}

#[test]
fn footnotes_and_block_ids_are_read_from_the_text() {
    use iron_sheets_md::model::{block_ids, footnote_defs, footnote_jump};
    let src = "Use[^b] it ^id-1\n\n```\n[^no]: code ^no\n```\n> [^b]: Body\n\n[^\u{fc}]: \u{e4}\n[^B]: twice\n[^two words]: no\n";
    let defs: Vec<_> = footnote_defs(src)
        .iter()
        .map(|d| (d.label, d.body, d.line))
        .collect();
    assert_eq!(defs, [("b", "Body", 5), ("\u{fc}", "\u{e4}", 7)]);
    assert_eq!(block_ids(src), [("id-1", "Use[^b] it")]);
    for at in 3..=6 {
        assert_eq!(footnote_jump(src, at), Some(5), "{at}");
    }
    assert_eq!(footnote_jump(src, 1), None);
    assert_eq!(footnote_jump(src, 9), None);
    assert_eq!(footnote_jump(src, src.find("^b]:").expect("def")), Some(0));
    assert_eq!(footnote_jump(src, src.find("\u{fc}]").expect("def")), None);
    for at in 0..=src.len() + 1 {
        let _ = footnote_jump(src, at);
    }
    let hostile = "[^".repeat(200_000);
    let t = std::time::Instant::now();
    let _ = (
        footnote_jump(&hostile, hostile.len()),
        footnote_defs(&hostile),
    );
    assert!(t.elapsed().as_secs() < 2, "{:?}", t.elapsed());
}

#[test]
fn hostile_notes_parse_in_time() {
    let n = 100_000;
    for (name, text) in [
        ("tags", format!("<div>\n{}", "<a ".repeat(n))),
        ("glued tags", format!("<div>\n{}", "<a".repeat(n))),
        (
            "entities",
            format!("<div>\n<b title='{}'>", "&".repeat(4 * n)),
        ),
        ("escaped dollars", "\\$x ".repeat(n)),
        ("display", format!("$ a $\n\n$$\n{}", "5$\n".repeat(n))),
    ] {
        assert!(
            super::highlight::runs_within(5_000, || parse(&text)),
            "{name}"
        );
    }
}
