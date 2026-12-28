# Translating iron sheets

The interface is English in the code; translations are [Project Fluent](https://projectfluent.org) files in
`crates/app-core/lang/`. Today there is German (`de.ftl`). Decision and numbers: [adr/appcore-i18n.md](adr/appcore-i18n.md).

## The two files

| File | Who writes it | What it holds |
|-|-|-|
| `lang/en.ftl` | generated, never edited by hand | one message per English text found in the code: `id = English text` |
| `lang/de.ftl` | translators | the same ids with the German text |

The English text in the code is the key; the id only joins the two files. `en.ftl` groups the messages by the
source file that uses them (`## crates/...` comments), sorted by id, so moving code inside a file does not change it.

```ftl
## crates/ui-egui/src/settings.rs

search-settings = Search settings
```
```ftl
search-settings = Einstellungen durchsuchen
```

Placeholders are Fluent variables: the code's `{n}` is `{ $n }` in the files. A translation must use the same
variables as its English message (the test `translations_keep_the_placeholders_of_their_key` checks it). Plurals are
Fluent selectors on `$n`:

```ftl
n-matching-shortcuts-in-keyboard =
    { $n ->
        [one] { $n } passendes Kürzel unter Tastatur
       *[other] { $n } passende Kürzel unter Tastatur
    }
```

Leading or trailing spaces and braces are written as string literals (`{"    "}`, `{"{"}`), as `en.ftl` shows them.

## Making a string translatable (code)

```rust
use iron_sheets_app_core::i18n::{fill, tr, trn};
ui.label(tr("Search settings"));                                   // &'static str
ui.label(fill(tr("Saved {name}"), &[("name", &file)]));            // placeholders
ui.label(trn("{n} note", "{n} notes", count));                     // plural, fills {n}
const ROWS: &[&str] = &[iron_sheets_app_core::tr_noop!("Theme")];  // marks a key in a const; translate with tr() where shown
```

- Only plain string literals are found: `tr(r"...")` fails the test, `tr(variable)` is looked up but its text needs a
  `tr_noop!` (or a `tr`) somewhere with the literal.
- Never `format!` around a translated template; use `fill`.
- Variable names: letters, digits, `_`, `-`, starting with a letter.

Then:

```sh
I18N_BLESS=1 cargo test -p iron-sheets-app-core i18n    # rewrites lang/en.ftl from the sources
cargo test -p iron-sheets-app-core i18n                 # lists every id missing in lang/de.ftl, with its English text and source line
```

Add each listed id to `lang/de.ftl`; delete ids the test calls stale. Ids of existing texts never change when
`en.ftl` is regenerated.

## What stays English

- Ids and anything compared in code: command ids, git op labels (`GitOp::label`, `op_label`; mark them with `tr_noop!`
  and translate where they are shown), `LAYOUT` row labels (they match the English item labels), config keys, key names
  in `keys.rs`, the `"Default"` workspace name.
- Data that leaves the process or becomes a file name: default file names (`Untitled`, `New folder`, `Shared note`),
  the stash message written into git, reasons sent to a peer in collab frames, the default collaborator name `Guest`.
- Developer text: log lines, plugin log lines and plugin load errors (they are for plugin authors), wire protocol
  errors, `EditError` (its text also goes to the plugin log), the translation loader's own errors.
- Errors from std, git or the OS: only the template around them is translated (`fill(tr("Cannot save {path}: {error}"), ...)`).
  The few a user meets with notes (missing file, no permission, full disk, read-only, too large, not a text file) are put
  into plain words by `command::error_text`.

A cached text built from `tr` must be rebuilt when the language changes: key the cache with `i18n::current()` (see
`StatusBarModel`, `LinksModel`, `PaletteModel`) or rebuild it on `settings_gen`.

## German terms

| English | German |
|-|-|
| workspace | Arbeitsbereich |
| note / folder | Notiz / Ordner |
| caret | Schreibmarke |
| Source / Live / Split / Preview (view modes) | Quelltext / Live / Geteilt / Vorschau |
| theme / snippet | Farbschema / Snippet |
| backlinks | Rückverweise |
| embed | Einbettung |
| toolbar / status bar / sidebar | Symbolleiste / Statusleiste / Seitenleiste |
| stage / unstage / commit / push / pull / fetch / stash / branch / remote | Stagen / Unstagen / Commit / Push / Pull / Fetch / Stash / Branch / Remote |
| hunk | Abschnitt |
| Ctrl (in prose) | Strg (shortcut texts from `format_shortcut` stay `Ctrl`) |

Address the user with "du", as the existing texts do.

## A new language

Add a `xx.ftl`, a `Lang` variant and its id in `crates/app-core/src/i18n/`, the catalogue in `catalog.rs`, and a row in
`settings_model::LANGUAGES` (the language's own name). Languages with right-to-left script or CJK need the font and
layout work in [plans/i18n.md](plans/i18n.md) first.
