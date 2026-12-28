use super::*;

fn svg(inner: &str) -> bool {
    safe_svg(
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">{inner}</svg>"
        )
        .as_bytes(),
    )
}

#[test]
fn ordinary_svgs_pass() {
    for ok in [
        "<defs><linearGradient id=\"g\"/></defs><rect fill=\"url(#g)\" style=\"stroke:url('#g')\"/>",
        "<use xlink:href=\"#a\"/><image href=\"data:image/png;base64,AAAA\"/>",
        "<style>.a{fill:red} @font-face{src:url(data:font/woff;base64,AA)}</style>",
        "<g xmlns:i=\"http://inkscape\" i:export=\"C:\\out.png\"/>",
        "<text>see https://example.com and javascript: too</text>",
    ] {
        assert!(svg(ok), "{ok}");
    }
    let cell =
        "&lt;mxCell id=&quot;2&quot; style=&quot;rounded=0;html=1;&quot; vertex=&quot;1&quot;/&gt;";
    let draw_io = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" content=\"&lt;mxfile&gt;{}&lt;/mxfile&gt;\"><defs/><g><rect width=\"120\" height=\"60\" pointer-events=\"all\"/></g></svg>",
        cell.repeat(300)
    );
    assert!(safe_svg(draw_io.as_bytes()));
    let rule = ".a[b=c]{fill:red}".repeat(400);
    assert!(svg(&format!(
        "<!-- {} --><style>{rule}</style>",
        "=".repeat(400)
    )));
    let doctype = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\"><svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    assert!(safe_svg(doctype.as_bytes()));
}

#[test]
fn svgs_that_run_code_or_fetch_something_are_refused() {
    for bad in [
        "<script>x</script>",
        "<g onload=\"x\"/>",
        "<g OnClick=\"x\"/>",
        "<foreignObject><p xmlns=\"http://www.w3.org/1999/xhtml\"/></foreignObject>",
        "<h:iframe xmlns:h=\"http://www.w3.org/1999/xhtml\"/>",
        "<a xlink:href=\"java&#10;script:x\"/>",
        "<a href=\"https://example.com\"/>",
        "<image href=\"//example.com/x.png\"/>",
        "<image href=\"file:///etc/passwd\"/>",
        "<image href=\"data:image/svg+xml;base64,AA\"/>",
        "<use href=\"other.svg#a\"/>",
        "<animate attributeName=\"xlink:href\" to=\"x\"/>",
        "<animate attributeName=\"x\" values=\"javascript:x\"/>",
        "<g xml:base=\"https://example.com/\"/>",
        "<rect fill=\"url(https://example.com/x)\"/>",
        "<rect style=\"fill:\\75rl(x)\"/>",
        "<style>@import 'x.css';</style>",
        "<style>a{background:image-set('https://example.com/x' 1x)}</style>",
        "<style><![CDATA[a{background:URL( 'https://example.com')}]]></style>",
        "<?xml-stylesheet href=\"x.xsl\"?>",
        "<style>@im<!---->port \"https:/<!---->/example.com/x\"</style>",
        "<style>@im<![CDATA[port 'x']]></style>",
        "<style>a{b:url(<!---->x.png)}</style>",
        "<style>a{b:image(\"https:/example.com/x\")}</style>",
        "<rect style=\"b:image('https:example.com/x')\"/>",
        "<style>a{b:image-set('x.png' 1x)}</style>",
        "<rect style=\"b:-webkit-image-set('x.png' 1x)\"/>",
        "<style><g/></style>",
        "<style>a{b:image(\"ht\ttps:/example.com/x\")}</style>",
    ] {
        assert!(!svg(bad), "{bad}");
    }
    let body = "<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    for head in [
        "<!DOCTYPE svg [<!ATTLIST svg onload CDATA \"x\">]>",
        "<!DOCTYPE svg [<!ENTITY % a \"x\"> %a;]>",
        "<?xml version=\"1.0\" encoding=\"UTF-7\"?>",
        "<?xml-stylesheet href=\"x.xsl\"?>",
    ] {
        assert!(!safe_svg(format!("{head}{body}").as_bytes()), "{head}");
    }
    assert!(!safe_svg(b"<html/>") && !safe_svg(b"") && !safe_svg(b"\xff\xfe<\0"));
}

#[test]
fn svgs_built_to_take_forever_are_answered_at_once() {
    let fill = |n: usize, f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<String>();
    let nested = |n, tag: &str| format!("{}{}", tag.repeat(n), "</style>".repeat(n));
    for (what, inner) in [
        ("nested styles", nested(200_000, "<style>")),
        (
            "attributes",
            format!("<g {}/>", fill(700_000, &|i| format!("a{i}='' "))),
        ),
        (
            "attributes behind a quote",
            format!(
                "<!-- ' --><g {}/>",
                fill(700_000, &|i| format!("a{i}=\"\" "))
            ),
        ),
        (
            "namespaces",
            format!(
                "{}{}",
                fill(60_000, &|i| format!("<g xmlns:a{i}='u{i}'>")),
                "</g>".repeat(60_000)
            ),
        ),
        (
            "text parts",
            format!("<g>{}</g>", "<![CDATA[a]]>".repeat(300_000)),
        ),
        (
            "style parts",
            format!("<style>{}</style>", "a<!---->".repeat(400_000)),
        ),
    ] {
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || tx.send(svg(&inner)));
        let done = rx.recv_timeout(std::time::Duration::from_secs(3));
        assert!(done.is_ok(), "{what}");
    }
}

#[test]
fn a_guest_folder_takes_a_bounded_number_of_files() {
    let d = tempfile::tempdir().expect("dir");
    let mut t = Taken::default();
    let gif = |n| (n, hash(b"GIF89a"));
    for i in 0..MAX_BLOBS {
        t.files.insert(d.path().join(format!("{i}.gif")), gif(1));
    }
    let r = t.write(d.path(), "one/more.gif", b"GIF89a");
    assert!(r.is_err() && t.dirs.is_empty());
    t.files.clear();
    t.files.insert(d.path().join("big.gif"), gif(MAX_TOTAL));
    assert!(t.write(d.path(), "more.gif", b"GIF89a").is_err());
    t.files.clear();
    let over = [b"GIF89a".to_vec(), vec![0; wire::MAX_BLOB]].concat();
    assert!(t.write(d.path(), "over.gif", &over).is_err());
    let over = [b"<svg/>".to_vec(), vec![b' '; MAX_SVG]].concat();
    assert_eq!(
        t.write(d.path(), "over.svg", &over),
        Err(tr("too large").into())
    );
    t.dirs = vec![PathBuf::new(); super::super::MAX_DIRS];
    assert!(t.write(d.path(), "one/more.gif", b"GIF89a").is_err());
    assert_eq!(std::fs::read_dir(d.path()).expect("dir").count(), 0);
}

#[test]
fn waiting_files_count_with_their_names() {
    let (tx, _jobs) = crossbeam_channel::unbounded();
    let (_out, rx) = crossbeam_channel::unbounded();
    let mut b = Blobs {
        writer: Some(Writer {
            tx,
            rx,
            stop: Default::default(),
            waiting: Default::default(),
            thread: std::thread::spawn(Taken::default),
        }),
        ..Default::default()
    };
    let rel = "n".repeat(1000);
    let n = (0..100_000).find(|_| !b.write(Path::new("/none"), rel.clone(), Vec::new()));
    assert!(n.is_some_and(|n| n * 1064 <= MAX_WAITING), "{n:?}");
}
