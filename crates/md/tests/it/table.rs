use iron_sheets_md::table::*;

fn tab(text: &str) -> Table {
    parse(text, 0..text.trim_end_matches(['\n', '\r']).len())
        .unwrap_or_else(|| panic!("no table: {text:?}"))
}

fn cells(text: &str, t: &Table) -> Vec<Vec<String>> {
    t.rows
        .iter()
        .map(|r| {
            r.cells
                .iter()
                .map(|c| text[c.content.clone()].to_owned())
                .collect()
        })
        .collect()
}

fn apply(text: &str, e: &Edits) -> String {
    let mut out = text.to_owned();
    for w in e.edits.windows(2) {
        assert!(
            w[0].0.end <= w[1].0.start,
            "sorted and disjoint: {:?}",
            e.edits
        );
    }
    for (r, s) in e.edits.iter().rev() {
        assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
        out.replace_range(r.clone(), s);
    }
    assert!(
        e.caret <= out.len() && out.is_char_boundary(e.caret),
        "caret {} in {out:?}",
        e.caret
    );
    out
}

fn show(text: &str, e: &Edits) -> String {
    let mut s = apply(text, e);
    s.insert(e.caret, '‸');
    s
}

const F: &str = "| Name  | Qty |\n| :---- | --: |\n| apple |   3 |\n| pear  |  10 |\n";

#[test]
fn parses_cells_alignments_and_outer_pipes() {
    let t = tab(F);
    assert_eq!(
        cells(F, &t),
        [
            vec!["Name", "Qty"],
            vec![":----", "--:"],
            vec!["apple", "3"],
            vec!["pear", "10"]
        ]
    );
    assert_eq!(t.aligns, [Align::Left, Align::Right]);
    assert_eq!((t.delim, t.outer_pipes), (1, true));
    assert_eq!(&F[t.rows[2].line.clone()], "| apple |   3 |");
    let s = "a | b | c\n:-:|---|-:\n1 | 2 | 3\n";
    let t = tab(s);
    assert_eq!(
        cells(s, &t),
        [
            vec!["a", "b", "c"],
            vec![":-:", "---", "-:"],
            vec!["1", "2", "3"]
        ],
        "no outer pipes"
    );
    assert_eq!(
        (t.aligns.as_slice(), t.outer_pipes),
        ([Align::Center, Align::None, Align::Right].as_slice(), false)
    );
    let s = "| a | b\n|---|---\n| 1 | 2\n";
    assert_eq!(
        cells(s, &tab(s))[2],
        ["1", "2"],
        "leading pipe, no trailing one"
    );
}

#[test]
fn escaped_pipes_and_pipes_in_code() {
    let s = "| a | b |\n|-|-|\n| x \\| y | `p \\| q` |\n| `c | d` |\n";
    let t = tab(s);
    assert_eq!(
        cells(s, &t)[2],
        ["x \\| y", "`p \\| q`"],
        "`\\|` stays in its cell, in inline code too"
    );
    assert_eq!(
        cells(s, &t)[3],
        ["`c", "d`"],
        "an unescaped pipe splits inline code (GFM)"
    );
}

#[test]
fn crlf_ragged_empty_and_multibyte() {
    let s = "| ä | ö |\r\n|---|---|\r\n| ü |\r\n| 1 | 2 | 3 |\r\n|  | 日本 |\r\n";
    let t = tab(s);
    assert_eq!(
        cells(s, &t),
        [
            vec!["ä", "ö"],
            vec!["---", "---"],
            vec!["ü"],
            vec!["1", "2", "3"],
            vec!["", "日本"]
        ]
    );
    assert!(
        t.rows.iter().all(|r| !s[r.line.clone()].contains('\r')),
        "lines without the CR"
    );
    let empty = &t.rows[4].cells[0];
    assert_eq!(
        (
            empty.slot.len(),
            empty.content.start - empty.slot.start,
            empty.content.len()
        ),
        (2, 1, 0),
        "an empty cell: one byte into its slot"
    );
}

#[test]
fn no_table_without_a_matching_delimiter_row() {
    for s in [
        "| a | b |\n|---|\n",
        "| a | b |\n| x | y |\n",
        "| a |\n|-x-|\n",
        "a\n---\n",
        "| a |\n",
    ] {
        let end = s.trim_end().len();
        assert_eq!(parse(s, 0..end), None, "{s:?}");
    }
    assert!(parse("|a|\n|-|\n", 0..7).is_some(), "one column");
}

#[test]
fn slots_match_comrak() {
    let s = "| h1 | h2 | h3 |\n|---|:-:|--|\n| a \\| b | `c \\| d` | e |\n|f|g\\\\|h|\n| é | 日本 |   |\n";
    let arena = comrak::Arena::new();
    let mut o = comrak::Options::default();
    o.extension.table = true;
    let root = comrak::parse_document(&arena, s, &o);
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(s.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let mut theirs: Vec<Vec<std::ops::Range<usize>>> = Vec::new();
    for n in root.descendants() {
        if matches!(n.data().value, comrak::nodes::NodeValue::TableRow(_)) {
            theirs.push(
                n.children()
                    .map(|c| {
                        let p = c.data().sourcepos;
                        let ls = line_starts[p.start.line - 1];
                        ls + p.start.column - 1..ls + p.end.column
                    })
                    .collect(),
            );
        }
    }
    let t = tab(s);
    let ours: Vec<Vec<_>> = t
        .rows
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != t.delim)
        .map(|(_, r)| r.cells.iter().map(|c| c.slot.clone()).collect())
        .collect();
    assert_eq!(theirs.len(), ours.len());
    for (a, b) in theirs.iter().zip(&ours) {
        assert_eq!(
            &a[..b.len().min(a.len())],
            &b[..b.len().min(a.len())],
            "{s:?}"
        );
    }
}

#[test]
fn columns_counts_cells_as_parse_splits_them() {
    let rows = [
        ("| a | b |", 2),
        ("a | b", 2),
        ("| a | b", 2),
        ("a |", 1),
        ("|a|", 1),
        ("| x \\| y | z |", 2),
        ("  | a |  ", 1),
        ("a", 0),
        ("| a | |", 2),
    ];
    for (l, n) in rows {
        assert_eq!(columns(l), n, "{l:?}");
        if n > 0 {
            let s = format!("{l}\n{}", "|-".repeat(n));
            assert_eq!(tab(&s).rows[0].cells.len(), n, "parse agrees: {l:?}");
        }
    }
}

#[test]
fn cell_at_and_snap() {
    let t = tab(F);
    let apple = F.find("apple").unwrap_or(0);
    assert_eq!(cell_at(&t, apple + 2), Some((2, 0)));
    assert_eq!(
        cell_at(&t, apple - 2),
        Some((2, 0)),
        "on the leading pipe: the first cell"
    );
    let three = F.find('3').unwrap_or(0);
    assert_eq!(cell_at(&t, three), Some((2, 1)));
    assert_eq!(cell_at(&t, F.len()), None);
    assert_eq!(snap(&t, apple + 5, false), apple + 5);
    assert_eq!(snap(&t, apple + 6, false), apple + 5);
    assert_eq!(snap(&t, apple + 6, true), three);
    assert_eq!(snap(&t, three - 1, false), apple + 5);
    assert_eq!(snap(&t, three - 1, true), three);
    assert_eq!(
        snap(&t, apple - 2, false),
        apple,
        "before the first cell: its start"
    );
}

#[test]
fn a_motion_past_a_cell_goes_on_to_the_next_cell_row_or_out_of_the_table() {
    let text = format!("x\n{F}y\n");
    let t = parse(&text, 2..2 + F.trim_end().len()).unwrap_or_else(|| panic!("no table"));
    let at = |s: &str| text.find(s).unwrap_or(0);
    let m = |from: usize, to: usize| snap_motion(&text, &t, from, to);
    assert_eq!(
        m(at("apple"), at("apple") + 1),
        at("apple") + 1,
        "inside a cell: as it is"
    );
    assert_eq!(
        m(at("apple") + 5, at("apple") + 6),
        at("3"),
        "Right past a cell: the next one's start"
    );
    assert_eq!(
        m(at("3"), at("3") - 1),
        at("apple") + 5,
        "Left: the previous one's end"
    );
    assert_eq!(
        m(at("apple"), at("apple") - 1),
        at("Qty") + 3,
        "Left from a row's first cell: the row above, the delimiter row skipped"
    );
    assert_eq!(
        m(at("Qty") + 3, at("Qty") + 4),
        at("apple"),
        "Right from the header's last cell: the first body row"
    );
    assert_eq!(
        m(at("apple"), at(":--")),
        at("Qty") + 3,
        "a word motion onto the delimiter row"
    );
    assert_eq!(
        m(at("Name"), at("Name") - 1),
        1,
        "Left out of the table: the end of the line above"
    );
    assert_eq!(
        m(at("10") + 2, at("10") + 3),
        text.len() - 2,
        "Right out of the table: the start of the line below"
    );
    assert_eq!(
        m(at("x"), at("x") + 1),
        at("x") + 1,
        "outside the table: as it is"
    );
    let t = tab(F.trim_end());
    let end = F.trim_end().len();
    assert_eq!(
        snap_motion(F.trim_end(), &t, end - 2, end - 1),
        end - 2,
        "at the text's end: stays"
    );
}

#[test]
fn ops_by_name_and_format_keeps_the_caret_in_its_cell() {
    let s = "|a|bb|\n|-|-|\n|ccc|d|\n";
    let t = tab(s);
    let d = s.find('d').unwrap_or(0);
    assert_eq!(
        show(s, &run(s, &t, d + 1, Op::Format)),
        "| a   | bb  |\n| --- | --- |\n| ccc | d‸   |\n"
    );
    assert_eq!(
        run(s, &t, d, Op::InsertRow { below: true }),
        insert_row(s, &t, d, true)
    );
    assert_eq!(run(s, &t, d, Op::DeleteCol), delete_col(s, &t, d));
    assert_eq!(
        run(s, &t, d, Op::Align(Align::Right)),
        set_align(s, &t, d, Align::Right)
    );
}

#[test]
fn tab_and_enter_walk_the_cells_and_add_a_row_at_the_end() {
    let t = tab(F);
    let at = |s: &str| F.find(s).unwrap_or(0);
    assert_eq!(
        next_cell(F, &t, at("Name"), false),
        Move::Caret(at("Qty") + 3)
    );
    assert_eq!(
        next_cell(F, &t, at("Qty"), false),
        Move::Caret(at("apple") + 5),
        "the delimiter row is skipped"
    );
    assert_eq!(
        next_cell(F, &t, at("apple"), true),
        Move::Caret(at("Qty") + 3)
    );
    assert_eq!(
        next_cell(F, &t, at("Name"), true),
        Move::Caret(at("Name")),
        "before the first cell: stays"
    );
    assert_eq!(
        next_cell(F, &t, at("---"), false),
        Move::Caret(at("apple") + 5),
        "from the delimiter row on to the first row"
    );
    assert_eq!(
        next_cell(F, &t, at("---"), true),
        Move::Caret(at("Qty") + 3),
        "from the delimiter row back to the header"
    );
    assert_eq!(enter(F, &t, at("Name")), Move::Caret(at("apple") + 5));
    assert_eq!(enter(F, &t, at("3")), Move::Caret(at("10") + 2));
    let Move::Edit(e) = next_cell(F, &t, at("10"), false) else {
        panic!("a new row")
    };
    assert_eq!(show(F, &e), format!("{F}| ‸      |     |\n"));
    let Move::Edit(e) = enter(F, &t, at("10")) else {
        panic!("a new row")
    };
    assert_eq!(
        show(F, &e),
        format!("{F}|       |    ‸ |\n"),
        "same column (right-aligned)"
    );
}

#[test]
fn tab_in_a_row_that_is_still_being_written_goes_to_its_next_cell() {
    for row in ["| c", "| c |", "| c | "] {
        let text = format!("| a | b |\n| - | - |\n{row}");
        let t = tab(&text);
        let Move::Edit(e) = next_cell(&text, &t, text.rfind('c').unwrap_or(0) + 1, false) else {
            panic!("{row}: the missing cell")
        };
        let shown = show(&text, &e);
        assert!(shown.ends_with("\n| c   | ‸    |"), "{row}: {shown}");
    }
}

#[test]
fn row_and_column_ops() {
    let t = tab(F);
    let at = |s: &str| F.find(s).unwrap_or(0);
    assert_eq!(
        show(F, &insert_row(F, &t, at("apple"), true)),
        "| Name  | Qty |\n| :---- | --: |\n| apple |   3 |\n| ‸      |     |\n| pear  |  10 |\n"
    );
    assert_eq!(
        show(F, &insert_row(F, &t, at("Qty"), false)),
        "| Name  | Qty |\n| :---- | --: |\n|       |    ‸ |\n| apple |   3 |\n| pear  |  10 |\n",
        "above the header: below the delimiter row; right-aligned"
    );
    assert_eq!(
        show(F, &delete_row(F, &t, at("apple"))),
        "| Name | Qty |\n| :--- | --: |\n| ‸pear |  10 |\n"
    );
    assert!(
        delete_row(F, &t, at("Name")).edits.is_empty(),
        "the header stays"
    );
    let e = insert_col(F, &t, at("Name"), true);
    assert_eq!(
        show(F, &e),
        "| Name  | ‸    | Qty |\n| :---- | --- | --: |\n| apple |     |   3 |\n| pear  |     |  10 |\n"
    );
    assert!(
        e.edits.iter().all(|(r, s)| r.is_empty() && s.len() == 6),
        "one insertion per row: {:?}",
        e.edits
    );
    assert_eq!(
        show(F, &delete_col(F, &t, at("3"))),
        "| Name  |\n| :---- |\n| ‸apple |\n| pear  |\n"
    );
    let one = "| a |\n|---|\n";
    assert!(
        delete_col(one, &tab(one), 2).edits.is_empty(),
        "the last column stays"
    );
    assert_eq!(
        show(F, &set_align(F, &t, at("10") + 1, Align::Center)),
        "| Name  | Qty |\n| :---- | :-: |\n| apple |  3  |\n| pear  | 1‸0  |\n"
    );
}

#[test]
fn ops_with_the_caret_on_the_delimiter_row_act_on_the_header() {
    let s = "| a |\n|---|\n";
    let t = tab(s);
    let d = s.find('-').unwrap_or(0);
    assert_eq!(
        show(s, &insert_col(s, &t, d, true)),
        "| a   | ‸    |\n| --- | --- |\n"
    );
    assert_eq!(
        show(s, &set_align(s, &t, d, Align::Center)),
        "|  ‸a  |\n| :-: |\n",
        "centred"
    );
    let s2 = "| a | b |\n|---|---|\n| 1 | 2 |\n";
    assert_eq!(
        show(s2, &delete_col(s2, &tab(s2), s2.find('-').unwrap_or(0))),
        "| ‸b   |\n| --- |\n| 2   |\n"
    );
}

#[test]
fn a_one_column_table_keeps_its_pipes() {
    let s = "a |\n- |\n";
    assert_eq!(apply(s, &format(s, &tab(s))), "| a   |\n| --- |\n");
    let s = "a | b\n-|-\n";
    assert_eq!(
        apply(s, &delete_col(s, &tab(s), s.find('b').unwrap_or(0))),
        "| a   |\n| --- |\n"
    );
}

#[test]
fn a_final_line_break_in_the_block_is_no_row() {
    let s = "| a |\n|---|\n| 1 |\n";
    assert_eq!(parse(s, 0..s.len()).map(|t| t.rows.len()), Some(3));
}

#[test]
fn format_pads_keeps_the_style_and_is_idempotent() {
    let s = "|a|bb|\n|:-:|-:|\n|ccc|d|\n";
    let e = format(s, &tab(s));
    let f = apply(s, &e);
    assert_eq!(f, "|  a  |  bb |\n| :-: | --: |\n| ccc |   d |\n");
    assert_eq!(e.caret, f.trim_end().len(), "the caret at the table's end");
    assert!(format(&f, &tab(&f)).edits.is_empty(), "idempotent");
    assert!(format(F, &tab(F)).edits.is_empty());
    let s = "a|b\n-|-\nc|d\r\n";
    assert_eq!(
        apply(s, &format(s, &tab(s))),
        "a   | b\n--- | ---\nc   | d\r\n",
        "no outer pipes stay none"
    );
    let s = "a|b\n-|-\n|d\n";
    assert_eq!(
        apply(s, &format(s, &tab(s))),
        "| a   | b   |\n| --- | --- |\n| d   |     |\n",
        "`|d` is one cell; the empty last one needs the outer pipes"
    );
    let s = "| x | y |\r\n|-|-|\r\n| ü | 日本語 |\r\n";
    assert_eq!(
        apply(s, &format(s, &tab(s))),
        "| x   | y   |\r\n| --- | --- |\r\n| ü   | 日本語 |\r\n",
        "CRLF kept, widths in chars"
    );
}

#[test]
fn paste_fills_cells_from_a_spreadsheet_and_escapes_pipes() {
    let t = tab(F);
    let apple = F.find("apple").unwrap_or(0);
    let e = paste(F, &t, apple, "a|b");
    assert_eq!(
        show(F, &e),
        F.replacen("apple", "a\\|b‸apple", 1),
        "one line: inserted, the pipe escaped"
    );
    assert_eq!(
        show(F, &paste(F, &t, apple + 3, "le pie\n")),
        F.replacen("apple", "apple pie‸le", 1),
        "one line and its line break"
    );
    let e = paste(F, &t, apple, "x\ty\r\nz\tw\tv|\r\n");
    assert_eq!(
        show(F, &e),
        "| Name | Qty |     |\n| :--- | --: | --- |\n| x    |   y |     |\n| z    |   w | v\\|‸ |\n"
    );
}

#[test]
fn paste_keeps_a_quoted_spreadsheet_cell_with_a_line_break_in_one_cell() {
    let t = tab(F);
    let apple = F.find("apple").unwrap_or(0);
    assert_eq!(
        show(
            F,
            &paste(F, &t, apple, "\"a\r\nb\"\t\"say \"\"hi\"\"\"\r\nz\tw\r\n")
        ),
        "| Name   |      Qty |\n| :----- | -------: |\n| a<br>b | say \"hi\" |\n| z      |        w‸ |\n"
    );
    assert_eq!(
        show(F, &paste(F, &t, apple, "\"a\"\tb\"c\n\"open\tw")),
        "| Name  | Qty |\n| :---- | --: |\n| \"a\"   | b\"c |\n| \"open |   w‸ |\n",
        "quotes that no spreadsheet wrote stay"
    );
}

#[test]
fn ops_keep_crlf_and_indent() {
    let s = "  | a |\r\n  |---|\r\n  | b |\r\n";
    let t = tab(s);
    assert_eq!(
        apply(s, &insert_row(s, &t, s.find('b').unwrap_or(0), true)),
        "  | a   |\r\n  | --- |\r\n  | b   |\r\n  |     |\r\n"
    );
}

#[test]
fn clear_rows_columns_and_blocks_and_copy_cells() {
    let s = "| a | b | c |\n|---|---|---|\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n";
    let t = tab(s);
    let at = |x: &str| s.find(x).unwrap_or(0);
    assert_eq!(
        show(s, &run(s, &t, at("5"), Op::ClearRow)),
        "| a   | b   | c   |\n| --- | --- | --- |\n| 1   | 2   | 3   |\n|     | ‸    |     |\n"
    );
    assert_eq!(
        apply(s, &run(s, &t, at("2"), Op::ClearCol)),
        "| a   | b   | c   |\n| --- | --- | --- |\n| 1   |     | 3   |\n| 4   |     | 6   |\n"
    );
    let e = clear(s, &t, 2, 3, 1, 2, at("1") + 1);
    assert_eq!(
        show(s, &e),
        "| a   | b   | c   |\n| --- | --- | --- |\n| 1‸   |     |     |\n| 4   |     |     |\n"
    );
    assert_eq!(copy_cells(s, &t, 0, 2, 0, 2), "a\tb\tc\n1\t2\t3");
    let e = clear_typing(s, &t, (2, 3, 0, 1), at("5"), "x|");
    assert_eq!(
        show(s, &e),
        "| a   | b   | c   |\n| --- | --- | --- |\n|     |     | 3   |\n|     | x\\|‸ | 6   |\n"
    );
    let p = "| x\\|y | z |\n|---|---|\n";
    assert_eq!(copy_cells(p, &tab(p), 0, 0, 0, 1), "x|y\tz");
}

#[test]
fn rows_and_columns_move() {
    let s = "| a | b | c |\n|:--|---|--:|\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n| 7 | 8 | 9 |\n";
    let t = tab(s);
    let at = |x: &str| s.find(x).unwrap_or(0);
    assert_eq!(
        show(s, &run(s, &t, at("4"), Op::MoveRow { to: 0 })),
        "| a   | b   |   c |\n| :-- | --- | --: |\n| ‸4   | 5   |   6 |\n| 1   | 2   |   3 |\n| 7   | 8   |   9 |\n"
    );
    assert_eq!(
        apply(s, &run(s, &t, at("1"), Op::MoveRow { to: 9 })),
        "| a   | b   |   c |\n| :-- | --- | --: |\n| 4   | 5   |   6 |\n| 7   | 8   |   9 |\n| 1   | 2   |   3 |\n"
    );
    assert!(run(s, &t, at("a"), Op::MoveRow { to: 2 }).edits.is_empty());
    assert_eq!(
        apply(s, &run(s, &t, at("a"), Op::MoveCol { to: 2 })),
        "| b   |   c | a   |\n| --- | --: | :-- |\n| 2   |   3 | 1   |\n| 5   |   6 | 4   |\n| 8   |   9 | 7   |\n"
    );
}

#[test]
fn a_pasted_gfm_table_turns_into_tab_separated_cells() {
    assert_eq!(
        tsv_of_gfm("| a | b \\| c |\n|---|:-:|\n| 1 |  |\n").as_deref(),
        Some("a\tb | c\n1\t")
    );
    assert_eq!(
        tsv_of_gfm("x | y\n--|--\n1 | 2").as_deref(),
        Some("x\ty\n1\t2")
    );
    assert_eq!(
        tsv_of_gfm("| a |\n|---|\nplain line"),
        None,
        "text after the table"
    );
    assert_eq!(tsv_of_gfm("just | a pipe"), None);
    let s = "| h | i |\n|---|---|\n| 1 | 2 |\n";
    let t = tab(s);
    let clip = tsv_of_gfm("| x | y |\n|---|---|\n| p\\|q | r |").unwrap_or_default();
    assert_eq!(
        apply(s, &paste(s, &t, s.find('1').unwrap_or(0), &clip)),
        "| h    | i   |\n| ---- | --- |\n| x    | y   |\n| p\\|q | r   |\n"
    );
}

#[test]
fn every_op_at_every_caret_keeps_char_boundaries_around_nbsp() {
    let texts = [
        "| a\u{a0}b | [[Note]] |\n| - | - |\n| x\u{a0} | \u{a0}[[N\u{a0}x|al]] |\n",
        "| \u{a0} | b |\n|---|---|\n|\u{a0}| [l](u\u{a0}) |\n",
        "a\u{a0}|\u{a0}b\n-|-\n\u{a0}|[[x]]\u{a0}\n",
        "| x | y |\n| :-: | --: |\n| é\u{a0}字 | \u{a0}\u{a0} |\n",
    ];
    let ops = [
        Op::InsertRow { below: true },
        Op::DeleteRow,
        Op::InsertCol { right: false },
        Op::DeleteCol,
        Op::Align(Align::Center),
        Op::Format,
        Op::ClearRow,
        Op::ClearCol,
        Op::MoveRow { to: 0 },
        Op::MoveCol { to: 1 },
    ];
    for text in texts {
        let mut hl = Vec::new();
        iron_sheets_md::highlight::highlight(text, &mut hl);
        let mut h = iron_sheets_md::IncrementalHighlighter::new();
        h.update(text);
        let _ = iron_sheets_md::live::scan(&h);
        h.for_each_line(|r, toks| {
            let mut out = Vec::new();
            iron_sheets_md::live::marks(&text[r], toks, &mut out);
        });
        let t = tab(text);
        for at in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
            let _ = cell_at(&t, at);
            let _ = snap(&t, at, true);
            let _ = snap(&t, at, false);
            let _ = next_cell(text, &t, at, false);
            let _ = next_cell(text, &t, at, true);
            let _ = enter(text, &t, at);
            for to in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
                let _ = snap_motion(text, &t, at, to);
            }
            for op in ops {
                let e = run(text, &t, at, op);
                let _ = apply(text, &e);
            }
            let _ = apply(text, &paste(text, &t, at, "p\u{a0}\tq\u{a0}\n\u{a0}"));
        }
    }
}
