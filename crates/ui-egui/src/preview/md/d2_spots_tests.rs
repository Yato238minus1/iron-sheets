use super::super::d2_spots::WHOLE_MASKS;
use super::large::{files_in, waves};
use super::tests::{MS, PIXEL, TOUR};
use super::*;
use std::path::Path;

fn player(dir: &Path, src: &str) -> Player {
    let stop = CancellationToken::default();
    let view = View {
        moving: true,
        boards: Boards::Auto,
        ..Default::default()
    };
    let files: Arc<dyn Files> = files_in(dir);
    shoot(src, view, &files, &stop).unwrap().1
}

fn films() -> Vec<(&'static str, String)> {
    let moving = "{style.animated: true}";
    let many: String = (0..24)
        .map(|i| {
            let on = i % 5 == 0;
            format!(
                "n{i}: Node {i}\nn{i} -> n{}: e{i} {{style.animated: {on}}}\n",
                (i * 7 + 1) % 24
            )
        })
        .collect();
    let looks = format!(
        "a: A {{style: {{shadow: true; opacity: 0.6; fill-pattern: dots}}}}\nb: B {{style.3d: true}}\nc: C {{style.multiple: true}}\nd: D {{shape: oval; style.double-border: true}}\ne: E {{style.fill: \"linear-gradient(#f69d3c, #3f87a6)\"; style.underline: true}}\na -> b: x {moving}\nb -> c: y {{style: {{animated: true; opacity: 0.4; stroke-width: 6; stroke: red}}; source-arrowhead: 1 {{shape: diamond}}; target-arrowhead: * {{shape: cf-many}}}}\nc <-> d {moving}\nd -> e: z\n"
    );
    let boxes = format!(
        "g: Group {{style.opacity: 0.7; a -> b: in {moving}; c: Deep {{x -> y; x.style.shadow: true}}}}\ng.a -> o: out {moving}\no: Over {{style.animated: true; style.shadow: true}}\no2: {{shape: cylinder; style.animated: true; style.opacity: 0.5}}\no -> o2\n"
    );
    let over = format!(
        "vars: {{d2-config: {{layout-engine: tala}}}}\na: Aaa {{top: 0; left: 0; width: 200; height: 120}}\nb: Bbb {{top: 60; left: 120; width: 200; height: 120; style: {{opacity: 0.5; shadow: true}}}}\nc: Ccc {{top: 100; left: 40; width: 160; height: 90; style.animated: true}}\nd: Ddd {{top: 130; left: 150; width: 100; height: 100; shape: circle}}\na -> d: go {moving}\n"
    );
    let photo = "shape: image; icon: ./p.png; width: 240; height: 180";
    vec![
        ("many", many.clone()),
        (
            "sketch",
            format!("vars: {{d2-config: {{sketch: true}}}}\n{looks}"),
        ),
        ("looks", looks),
        ("boxes", boxes.clone()),
        (
            "sketched boxes",
            format!("vars: {{d2-config: {{sketch: true}}}}\n{boxes}"),
        ),
        ("overlap", over),
        (
            "icons",
            format!(
                "a -> b: {{icon: \"{PIXEL}\"; icon.style.animated: true}}\nb -> c: long way {{icon: ./p.gif; icon.style.animated: 2/s}}\na -> c {moving}\nd: Ddd {{icon: \"{PIXEL}\"}}\n"
            ),
        ),
        (
            "photo",
            format!("a: Aaa {{{photo}}}\nb: Bbb {{icon: ./p.gif}}\na -> b {moving}\nb -> c\n"),
        ),
        (
            "picture",
            "a: \"\" {shape: image; icon: ./p.gif}\na -> b: {icon: ./p.gif}\nc: Ccc {icon: ./p.gif; style.opacity: 0.5; d}\nb -> c.d: on\n".into(),
        ),
        (
            "legend",
            format!(
                "vars: {{d2-legend: {{a: Service {{style.animated: true}}; a -> b: Calls {moving}}}}}\nx -> y -> z\nx: {{near: top-left}}\nx.tooltip: tip\n"
            ),
        ),
        (
            "sequence",
            format!("shape: sequence_diagram\na -> b: ask {moving}\nb -> c: more\nc -> a: done {moving}\n"),
        ),
        (
            "tour",
            format!("{TOUR}{many}steps: {{1: {{x -> n1 {moving}}}; 2: {{x -> y: new}}}}\n"),
        ),
    ]
}

#[test]
fn a_frame_after_another_has_the_pixels_of_a_whole_one() {
    let t = tempfile::tempdir().unwrap();
    waves(900, 700).save(t.path().join("p.png")).unwrap();
    std::fs::write(t.path().join("p.gif"), super::moving::three_colors()).unwrap();
    for (name, src) in films() {
        let (one, other) = (player(t.path(), &src), player(t.path(), &src));
        let content = one.size()[0];
        let mut quick = 0;
        for scale in [0.31, 1.0, 1.7, 0.05, 1.0] {
            let w = (content * scale) as u32;
            for at in [
                0, 17, 130, 420, 433, 660, 850, 990, 1210, 1700, 1717, 2050, 433, 17,
            ] {
                let a = one.paint(at * MS, w).unwrap();
                quick += usize::from(one.painted_in_part());
                other.forget_frame();
                let b = other.paint(at * MS, w).unwrap();
                assert!(!other.painted_in_part());
                assert_eq!(a.size, b.size);
                let pairs = a.rgba.iter().zip(&b.rgba);
                let off = pairs.filter(|(a, b)| a != b).count();
                if off > 0 {
                    for (n, f) in [("part", &a), ("whole", &b)] {
                        let img = ColorImage::from_rgba_unmultiplied(f.size, &f.rgba);
                        super::tests::save(&format!("spots-{n}"), &img);
                    }
                }
                assert_eq!(off, 0, "{name} at {at} ms, {w} px wide");
            }
        }
        println!("{name}: {quick}");
        let least = if name == "tour" { 4 } else { 20 };
        assert!(quick > least, "{name}: {quick}");
    }
}

#[test]
fn a_mask_without_its_far_holes_hides_the_same() {
    let t = tempfile::tempdir().unwrap();
    waves(900, 700).save(t.path().join("p.png")).unwrap();
    std::fs::write(t.path().join("p.gif"), super::moving::three_colors()).unwrap();
    let mut all = films();
    let many = all[0].1.clone();
    let sketched = format!("vars: {{d2-config: {{sketch: true}}}}\n{many}");
    all.push(("sketched many", sketched));
    let borders: String = (0..12)
        .map(|i| format!("b{i}: Border {i} {{label.near: border-top-center; style.opacity: 0.{}}}\nb{i} -> b{}: over {{style.animated: true}}\n", i % 5 + 4, (i + 5) % 12))
        .collect();
    all.push(("borders", borders.clone()));
    let sketched = format!("vars: {{d2-config: {{sketch: true}}}}\n{borders}");
    all.push(("sketched borders", sketched));
    for (name, src) in all {
        let thin = player(t.path(), &src);
        WHOLE_MASKS.set(true);
        let whole = player(t.path(), &src);
        WHOLE_MASKS.set(false);
        let content = thin.size()[0];
        for scale in [0.37, 1.3] {
            let w = (content * scale) as u32;
            for at in [0, 333, 1210] {
                thin.forget_frame();
                whole.forget_frame();
                let a = thin.paint(at * MS, w).unwrap();
                let b = whole.paint(at * MS, w).unwrap();
                assert!(a.rgba == b.rgba, "{name} at {at} ms, {w} px wide");
            }
        }
    }
}

#[test]
fn a_hub_with_many_labels_stays_light() {
    let t = tempfile::tempdir().unwrap();
    let lines: String = (0..300)
        .map(|i| format!("hub -> n{i}: label {i}\n"))
        .collect();
    let src = format!("{lines}hub -> n5: {{style.animated: true}}\n");
    let thin = player(t.path(), &src).weight();
    WHOLE_MASKS.set(true);
    let whole = player(t.path(), &src).weight();
    WHOLE_MASKS.set(false);
    println!("HUB {thin} {whole}");
    assert!(
        thin < whole + whole / 4,
        "{thin} bytes, {whole} with whole masks"
    );
}

#[test]
#[ignore = "perf: cargo test --profile perf --features d2 d2_frame_times -- --ignored --nocapture"]
fn d2_frame_times() {
    let edges = |n: usize, moving: fn(usize) -> bool| -> String {
        let line = |i| {
            let on = moving(i);
            format!(
                "n{i} -> n{}: e{i} {{style.animated: {on}}}\n",
                (i * 7 + 1) % n
            )
        };
        (0..n).map(line).collect()
    };
    let cells: String = (0..300).map(|i| format!("n{i}: Node {i}\n")).collect();
    let t = tempfile::tempdir().unwrap();
    for (name, src) in [
        ("3 edges, all move", edges(3, |_| true)),
        ("50 edges, all move", edges(50, |_| true)),
        ("300 edges, one moves", edges(300, |i| i == 5)),
        ("300 edges, ten move", edges(300, |i| i % 30 == 5)),
        ("300 edges, all move", edges(300, |_| true)),
        (
            "grid of 300, one edge",
            format!("grid-columns: 15\n{cells}n3 -> n40: x {{style.animated: true}}\n"),
        ),
    ] {
        WHOLE_MASKS.set(true);
        let before = player(t.path(), &src);
        WHOLE_MASKS.set(false);
        let p = player(t.path(), &src);
        let [w, h] = p.size();
        let w = (2_097_152.0 * w / h).sqrt().min(w * 2.0) as u32;
        let took = |p: &Player, at: u64| {
            let t = std::time::Instant::now();
            p.paint(at * MS, w).unwrap();
            t.elapsed().as_secs_f64() * 1e3
        };
        let mut times: [Vec<f64>; 4] = Default::default();
        for i in 0..7 {
            before.forget_frame();
            p.forget_frame();
            times[0].push(took(&before, i * 50));
            times[1].push(took(&p, i * 50));
            times[2].push(took(&p, i * 50 + 17));
            times[3].push(took(&p, i * 50 + 34));
        }
        let [before, first, second, then] = times.map(|mut v| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        });
        eprintln!(
            "{name}, {w} px wide: before {before:.1} ms, first {first:.1} ms, second {second:.1} ms, then {then:.1} ms"
        );
    }
}
