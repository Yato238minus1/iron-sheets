use super::*;
use crate::d2::{follow, format, source_at};

pub(super) fn format_d2(state: &mut CoreMut<'_>) {
    let Some((path, caret)) = state.tabs.active_tab().map(|t| {
        let caret = t.cursor.clone().unwrap_or_default().start;
        (t.path.clone(), caret)
    }) else {
        return;
    };
    let Some(doc) = state.docs.get(&path).filter(|d| !d.read_only) else {
        return state.status.info(tr("The note is read-only"));
    };
    let Some(source) = source_at(&doc.text, doc.kind, caret) else {
        return state.status.info(tr("No D2 diagram at the caret"));
    };
    if source.text.len() > crate::d2::MAX_AT_ONCE {
        return state.status.info(tr("Too large to format"));
    }
    let new = match format(&source.text) {
        Ok(t) => t,
        Err(e) => {
            let e = e.lines().next().unwrap_or_default();
            let text = fill(tr("D2 not formatted: {error}"), &[("error", e)]);
            return state.status.error(text);
        }
    };
    if new == source.text {
        return state.status.info(tr("D2 is already formatted"));
    }
    let insert = source.put_back(&new);
    let own = follow(&source.text, &new, source.from_note(caret));
    let head = new.get(..own).unwrap_or_default();
    let at = source.body.start + own + source.prefix.len() * (head.matches('\n').count() + 1);
    let tx = Transaction {
        edits: vec![Edit {
            range: source.body,
            insert,
        }],
        select: Some(Selections::single(at..at)),
        origin: Origin::Command,
    };
    apply_transaction(state, &path, tx);
}
