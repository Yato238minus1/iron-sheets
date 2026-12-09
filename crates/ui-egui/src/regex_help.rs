use iron_sheets_app_core::i18n::tr;
use iron_sheets_app_core::tr_noop;

const ROWS: &[(&str, &str)] = &[
    (".", tr_noop!("any character except a line break")),
    (r"\d  \w  \s", tr_noop!("digit, word character, whitespace")),
    (r"\D  \W  \S", tr_noop!("not a digit, word character, whitespace")),
    ("[abc]  [^abc]  [a-z]", tr_noop!("one of, none of, range")),
    ("^  $", tr_noop!("start and end of a line")),
    (r"\b", tr_noop!("word boundary")),
    (r"\n", tr_noop!("line break (a match may span lines)")),
    ("*  +  ?", tr_noop!("0 or more, 1 or more, 0 or 1")),
    ("{3}  {2,5}  {2,}", tr_noop!("exactly 3, 2 to 5, at least 2")),
    ("*?  +?", tr_noop!("as few as possible")),
    ("a|b", tr_noop!("a or b")),
    ("(abc)", tr_noop!("capture group 1, 2, ...")),
    ("(?:abc)", tr_noop!("group without capture")),
    ("(?<name>abc)", tr_noop!("named capture group")),
    ("(?i)", tr_noop!("ignore case from here on")),
    (r"\.  \(  \\", tr_noop!("a special character as plain text")),
];

const REPLACE: &[(&str, &str)] = &[
    ("$1  ${name}", tr_noop!("text of group 1 or of a named group")),
    ("${1}x", tr_noop!("group 1 followed by x; $1x would mean a group named 1x")),
    ("$$", tr_noop!("a literal $")),
];

const MISSING: &[(&str, &str)] = &[
    (r"(A)\1", tr_noop!("backreference: rejected as an error")),
    ("(A)A  (A){2}", tr_noop!("instead: write the text or the group again")),
    ("(?=x)  (?!x)", tr_noop!("lookahead: match x as well, keep it with $1 in the replacement")),
    ("(?<=x)  (?<!x)", tr_noop!("lookbehind: match x as well, keep it with $1 in the replacement")),
];

fn table(ui: &mut egui::Ui, id: &str, rows: &[(&str, &'static str)]) {
    egui::Grid::new(id)
        .num_columns(2)
        .striped(true)
        .spacing([16.0, 2.0])
        .show(ui, |ui| {
            for (code, what) in rows {
                ui.label(egui::RichText::new(*code).monospace());
                ui.label(tr(what));
                ui.end_row();
            }
        });
}

pub fn show(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        return;
    }
    let mut shown = true;
    let mut close = false;
    egui::Window::new(tr("Regex help"))
        .id(egui::Id::unique("regex_help"))
        .open(&mut shown)
        .collapsible(false)
        .resizable(false)
        .default_width(460.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.6).show(ui, |ui| {
                ui.label(tr(
                    "Workspace search and find in the note use this syntax when Regular expression (.*) is on.",
                ));
                ui.add_space(6.0);
                ui.strong(tr("Not supported"));
                table(ui, "regex_help_missing", MISSING);
                ui.add_space(8.0);
                ui.strong(tr("In the replacement (find and replace)"));
                table(ui, "regex_help_replace", REPLACE);
                ui.add_space(8.0);
                ui.strong(tr("Syntax"));
                table(ui, "regex_help_syntax", ROWS);
            });
            ui.add_space(6.0);
            close = ui.button(tr("Close")).clicked()
                || (!ctx.text_edit_focused()
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
        });
    *open = shown && !close;
}
