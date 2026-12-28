use super::*;

fn too_large(xml: &str) -> bool {
    matches!(tree(xml), Err(Error::TooLarge))
}

#[test]
fn xml_is_counted_before_it_is_parsed() {
    let aside = |inner: String| format!("<a><!--{inner}--></a>");
    assert!(too_large(&aside("<".repeat(MAX_NODES))));
    assert!(too_large(&aside("=".repeat(MAX_ATTRS + 1))));
    let attrs = |n: usize| {
        let list: String = (0..n).map(|i| format!(" a{i}='>'")).collect();
        format!("<a{list}>x</a>")
    };
    assert!(tree(&attrs(MAX_TAG_ATTRS)).is_ok());
    assert!(too_large(&attrs(MAX_TAG_ATTRS + 1)));
    let text = format!("<a>{}</a>", "a = b; ".repeat(1000));
    assert!(tree(&text).is_ok());
}

#[test]
fn nesting_and_namespaces_are_limited_before_the_parse() {
    let nest = |n: usize, inside: &str| {
        let open: String = (0..n)
            .map(|i| format!("<a xmlns:n{i}='u{i}' xmlns:m{i}='v{i}'>{inside}"))
            .collect();
        format!("{open}{}", "</a>".repeat(n))
    };
    assert!(tree(&nest(200, "")).is_ok());
    for hidden in ["", "<!--</a>-->", "<![CDATA[</a>]]>", "<?p </a>?>"] {
        assert!(tree(&nest(300, hidden)).is_err(), "{hidden}");
    }
    let wide: String = (0..250).map(|i| format!(" xmlns:n{i}='u{i}'")).collect();
    let many = "<b xmlns:x='x'/>".repeat(100_000);
    assert!(too_large(&format!("<a{wide}>{many}</a>")));
    let usual = "<b xmlns:x='x'/>".repeat(50_000);
    assert!(tree(&format!("<a>{usual}</a>")).is_ok());
}
