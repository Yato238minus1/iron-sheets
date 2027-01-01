use super::*;

pub(super) fn apply_transaction(state: &mut CoreMut<'_>, path: &Path, tx: Transaction) -> bool {
    let caret = tx.select.as_ref().map(Selections::primary_range);
    let before = state
        .tabs
        .find(path)
        .map(|i| state.tabs.tabs[i].sel.clone());
    let Some(doc) = state.docs.get_mut(path) else {
        return false;
    };
    let applied = doc.apply_at(tx, before, std::time::Instant::now()).is_ok();
    if applied {
        if let (Some(i), Some(sel)) = (state.tabs.find(path), caret) {
            state.tabs.tabs[i].pending_cursor = Some(sel);
        }
    }
    applied
}

pub fn nth_line_start(text: &str, line: u32) -> usize {
    if line == 0 {
        0
    } else {
        text.match_indices('\n')
            .nth(line as usize - 1)
            .map_or(text.len(), |(i, _)| i + 1)
    }
}

pub(super) fn insert_text(state: &mut CoreMut<'_>, text: String) {
    let Some(tab) = state.tabs.active_tab() else {
        return;
    };
    let (path, sel) = (tab.path.clone(), tab.cursor.clone());
    let Some(doc) = state.docs.get(&path) else {
        return;
    };
    let n = doc.text.len();
    let fix = |b| crate::editor::floor_boundary(&doc.text, b);
    let sel = sel.map_or(n..n, |r| fix(r.start)..fix(r.end));
    let end = sel.start + text.len();
    state.commands.insert(
        0,
        Command::ApplyEdit {
            path,
            range: sel,
            insert: text,
            select: Some(end..end),
        },
    );
}

pub(super) fn apply_edit(
    state: &mut CoreMut<'_>,
    path: &Path,
    range: Range<usize>,
    insert: String,
    select: Option<Range<usize>>,
) {
    let caret =
        select.unwrap_or_else(|| (range.start + insert.len())..(range.start + insert.len()));
    let tx = Transaction {
        edits: vec![Edit { range, insert }],
        select: Some(Selections::single(caret)),
        origin: Origin::Command,
    };
    apply_transaction(state, path, tx);
}

pub(super) fn replace(
    state: &mut CoreMut<'_>,
    path: &Path,
    range: Range<usize>,
    insert: String,
) -> bool {
    let end = range.start + insert.len();
    let tx = Transaction {
        edits: vec![Edit { range, insert }],
        select: Some(Selections::caret(end)),
        origin: Origin::Command,
    };
    apply_transaction(state, path, tx)
}

pub(super) fn table(state: &mut CoreMut<'_>, op: TableOp) {
    let Some(tab) = state.tabs.active_tab() else {
        return;
    };
    let (path, at) = (tab.path.clone(), tab.cursor.as_ref().map_or(0, |r| r.start));
    let Some(doc) = state.docs.get(&path) else {
        return;
    };
    let Some(t) = crate::editor::action::table_at(&doc.text, at) else {
        return state.status.info(tr("The caret is not in a table"));
    };
    let e = iron_sheets_md::table::run(&doc.text, &t, at, op);
    if !e.edits.is_empty() {
        let edits = e
            .edits
            .into_iter()
            .map(|(range, insert)| Edit { range, insert })
            .collect();
        apply_transaction(
            state,
            &path,
            Transaction {
                edits,
                select: Some(Selections::caret(e.caret)),
                origin: Origin::Command,
            },
        );
    }
}

pub fn table_snippet(text: &str, sel: Range<usize>) -> (String, usize) {
    let blank = |l: &str| l.trim().is_empty();
    let line_start = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    let above = text[..line_start.saturating_sub(1)]
        .rsplit('\n')
        .next()
        .filter(|_| line_start > 0);
    let before = match (sel.start > line_start, above) {
        (true, _) => "\n\n",
        (false, Some(l)) if !blank(l) => "\n",
        _ => "",
    };
    let rest = &text[sel.end..];
    let after = match rest.strip_prefix('\n') {
        _ if rest.is_empty() => "\n",
        Some(next) if blank(next.split('\n').next().unwrap_or("")) => "",
        Some(_) => "\n",
        None => "\n\n",
    };
    (
        format!("{before}|   |   |   |\n| --- | --- | --- |\n|   |   |   |{after}"),
        sel.start + before.len() + 2,
    )
}

pub(super) fn insert_table(state: &mut CoreMut<'_>) {
    let Some(tab) = state.tabs.active_tab() else {
        return;
    };
    let (path, sel) = (tab.path.clone(), tab.cursor.clone());
    let Some(doc) = state.docs.get(&path) else {
        return;
    };
    let n = doc.text.len();
    let sel = sel.map_or(n..n, |r| r.start.min(n)..r.end.min(n));
    if !doc.text.is_char_boundary(sel.start) || !doc.text.is_char_boundary(sel.end) {
        return;
    }
    let (insert, caret) = table_snippet(&doc.text, sel.clone());
    apply_transaction(
        state,
        &path,
        Transaction {
            edits: vec![Edit { range: sel, insert }],
            select: Some(Selections::caret(caret)),
            origin: Origin::Command,
        },
    );
}

pub(super) fn put_cursor_on_line(tab: &mut crate::tabs::Tab, text: &str, l: u32) {
    let at = nth_line_start(text, l);
    tab.pending_cursor = Some(at..at);
    if crate::fold::heading_level(crate::vlinks::line_at(text, at).1).is_some()
        && crate::fold::headings(text).binary_search(&at).is_ok()
    {
        tab.record_heading_jump(l as usize);
    }
}

pub(super) fn scroll_to_line(state: &mut CoreMut<'_>, l: u32) {
    if let Some(t) = state.tabs.active {
        let path = state.tabs.tabs[t].path.clone();
        if let Some(d) = state.docs.get(&path) {
            put_cursor_on_line(&mut state.tabs.tabs[t], &d.text, l);
        }
    }
}
