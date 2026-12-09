use syntect::dumps::dump_to_uncompressed_file;
use syntect::parsing::{SyntaxDefinition, SyntaxSetBuilder};

fn main() {
    let mut args = std::env::args_os().skip(1);
    let (Some(token), Some(grammar)) = (args.next(), args.next()) else {
        eprintln!(
            "usage: cargo run -p iron-sheets-ui-egui --example mksyntax -- <token[,token...]> <path-to.sublime-syntax>"
        );
        std::process::exit(2);
    };
    let tokens = match iron_sheets_ui_egui::preview::markdown::codehl::syntax_tokens(
        &token.to_string_lossy(),
    ) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("<token>: {e}");
            std::process::exit(2);
        }
    };
    let token = tokens.join(",");
    let yaml = std::fs::read_to_string(&grammar).expect("read grammar");
    let def =
        SyntaxDefinition::load_from_str(&yaml, false, Some(&tokens[0])).expect("parse grammar");
    let mut b = SyntaxSetBuilder::new();
    b.add(def);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/syntax");
    std::fs::create_dir_all(&dir).expect("create assets/syntax");
    dump_to_uncompressed_file(&b.build(), dir.join(format!("{token}.packdump")))
        .expect("write dump");
    println!("wrote {}", dir.join(format!("{token}.packdump")).display());
}
