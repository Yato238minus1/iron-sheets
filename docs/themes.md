# Themes and snippets

Two settings decide the colours: **Theme** (Settings > Appearance > Theme: Default, a built-in theme or a theme file)
and **Dark mode** (Settings > Appearance > Dark mode: Follow the system, Light or Dark; palette "Dark mode: ..."
commands, View > Dark mode). Every theme has a light and a dark variant, so the two are chosen independently.

A theme is a small TOML file that sets colours; a snippet is a theme without a name that you switch on next to any
theme (the analogue of an Obsidian CSS snippet). Both only set colours: fonts, sizes and layout stay in Settings.

## Where the files live

| What | Folder | Chosen in |
|-|-|-|
| Themes | `<config folder>/themes/<id>.toml` | Settings > Appearance > Theme (button "Themes" opens the folder, palette `view.themes_folder`) |
| Snippets | `<config folder>/snippets/<id>.toml` | Settings > Appearance > Snippets (one checkbox per file, "Snippets" opens the folder, palette `view.snippets_folder`) |

The id is the file name without `.toml`. The choice is stored in the config as `theme_file` (one id, empty for
Default) and `snippets` (the enabled ids); the dark mode is `theme` (`System`, `Light` or `Dark`).
Configs written before the split (no `themes_rev` key) that chose a one-variant theme load with the dark mode set to
that theme's `base`, so they look as before. A theme file with the id of a built-in replaces the built-in.

Built-in themes: `high-contrast-dark`, `sepia`, `fjord`, and `rose` ("Rosé", pure black background with gold text and glowing `#7300ff` neon royal-purple accents; read any of them with `iron_sheets_core::themes::BUILTIN` as a starting point).

## Theme file

```toml
name = "Solarized-ish"   # shown in the list; default: the file name
base = "light"           # the variant this file describes: "dark" (default) or "light"
glow = false             # optional: enable subtle neon glow around accent tokens & caret
glow_color = "#7300ff"   # optional glow tint in dark mode (defaults to ui_focus_ring)

[colors]                 # every key is optional; keys are listed below
accent = "#eee8d5"
editor_bg = "#fdf6e3"
editor_text = "#586e75"
link = "#268bd2"
ui_text = "#657b83"
preview_code_bg = "#eee8d580"
```

Colours are `#rgb`, `#rrggbb` or `#rrggbbaa` (the `#` may be left out). A key that is not in the table, a value
that is not a colour or not a string is skipped, and the status bar names it once when the file is loaded
(`Theme Solarized-ish: unknown key foo`). A file that does not parse falls back to the base theme and the status
bar names the file and line.

A theme with only `[colors]` (and at most one of the tables below) describes its `base` variant. The other variant
is derived from it: every colour keeps its hue and saturation and its HSL lightness is mirrored (L -> 1 - L), with a
slight push (gamma 1.2) that moves backgrounds (`accent`, `*_bg`, `*selection`) further toward the new background
side and every other colour further away from it, so text keeps its contrast. Sepia in Dark mode is a dark brown,
Fjord in Light mode a light blue-grey. A table for the other variant in such a file is ignored and the status bar
says so; write both tables to choose the other variant's colours yourself. The contrast check below covers the
derived variant too.

### Dark and light in one file

```toml
name = "Paper"

[colors]                 # both variants
link = "#3366cc"

[colors.dark]            # dark only, on top of [colors]
editor_bg = "#1b1b1b"

[colors.light]           # light only, on top of [colors]
editor_bg = "#fbfaf6"
```

A theme with both `[colors.dark]` and `[colors.light]` uses them for the two variants and ignores `base`.

## Snippets

A snippet file has the same `[colors]`, `[colors.dark]` and `[colors.light]` tables (`name` and `base` are ignored).
Enabled snippets stack in id order: a later snippet wins over an earlier one for the same key. Snippets apply to both
variants (their `[colors.dark]` / `[colors.light]` tables only to that one), with or without a theme.

```toml
# snippets/quiet-headings.toml
[colors]
heading = "#888888"
```

## Reload

At startup only the chosen files are read (with no theme file and no snippets nothing is read); a new choice is read
on a worker thread and shows a frame or two later, the old colours staying until then. While a theme file or a snippet
is in use, the `themes` and `snippets` folders are watched and a saved file applies about 150 ms later; the files are
read and parsed on the watcher thread, and a file that does not parse at that moment (an editor half-way through
saving) keeps the colours it had, with the error in the status bar. The palette
command "Reload themes and snippets" (`view.reload_themes`, also the "Reload" button next to the snippets) reads them
again on a worker thread, re-reads the theme and snippet lists, and starts watching folders created since.

## Precedence

From bottom to top; a higher layer wins for the same colour:

1. the built-in dark or light colours (with the accessibility adjustments and high contrast),
2. the theme file,
3. the enabled snippets, in id order,
4. your own colours from Settings > Appearance > Colors (stored as `colors_dark` / `colors_light`).

The group keys set several tokens: `accent` = `ui_selection` + `editor_selection` + `preview_quote_bar`, `link` =
`ui_link` + `editor_link` + `preview_link`, `heading` = `editor_heading` + `preview_heading`. A specific key in the
same layer (for example `preview_link`) wins over its group key, whatever their order in the file.

Professional mode ignores all of these: the theme, the snippets and your own colours (unless "No colour overrides,
themes or snippets" is off); its "Professional theme" row sets the dark mode while it is on.

## Contrast

After a theme or snippet loads, the text/background pairs of the accessibility test (UI text on panels and rows,
editor syntax colours on the editor pane (`panel_bg`), preview text on the panel and code background) are checked against
WCAG AA (4.5:1 for text, 3:1 for the focus ring and markup). The first pair below its minimum is named in one status
bar warning with the number of further pairs; the theme is applied anyway.

## Colour keys

The table is generated from the one the app reads (`THEME_KEYS` in `crates/app-core/src/theme_model.rs`); a unit
test fails, printing the table to paste here, when they differ. Keys with a Settings row are the ones of Settings > Appearance > Colors.

| Key | Sets |
|-|-|
| `accent` | Selected rows, selection and quote bar |
| `editor_bg` | Background of text fields and of the tab strip |
| `editor_text` | Plain text in the editor |
| `link` | Links in the editor, the preview and the interface |
| `heading` | Headings in the editor and the preview |
| `emphasis` | Italic text in the editor |
| `strong` | Bold text in the editor |
| `code` | Inline code and fences in the editor |
| `quote` | Block quotes in the editor |
| `marker` | Markup punctuation in the editor |
| `comment` | Comments in the editor |
| `keyword` | Keywords in the editor |
| `string` | Strings in the editor |
| `number` | Numbers in the editor |
| `tag` | Tags in the editor |
| `math` | Math in the editor |
| `panel_bg` | Background of panels, windows and menus: the sidebar, the editor and the preview |
| `ui_text` | Text of the interface |
| `ui_text_weak` | Secondary text of the interface (hints, counts) |
| `ui_text_strong` | Emphasised text of the interface (selected and open rows) |
| `ui_link` | Links in the interface |
| `ui_warn` | Warnings |
| `ui_error` | Errors |
| `ui_button_bg` | Background of buttons |
| `ui_button_text` | Text on buttons and other controls |
| `ui_hover_bg` | Background of a hovered button or row |
| `ui_hover_text` | Text of a hovered control |
| `ui_selection` | Selected rows and selected text in text fields |
| `ui_focus_ring` | Keyboard focus ring |
| `ui_separator` | Separator lines |
| `editor_heading` | Headings in the editor |
| `editor_code_bg` | Background of code in the editor |
| `editor_link` | Links in the editor |
| `editor_selection` | Text selection in the editor |
| `preview_text` | Body text in the preview |
| `preview_heading` | Headings in the preview |
| `preview_link` | Links in the preview |
| `preview_quote_bar` | Bar beside block quotes in the preview |
| `preview_code_bg` | Background of code blocks in the preview |
| `preview_rule` | Horizontal rules in the preview |
| `preview_table_border` | Table borders in the preview |
