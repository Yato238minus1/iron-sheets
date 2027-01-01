#![cfg_attr(
    not(test),
    warn(
        clippy::dbg_macro,
        clippy::expect_used,
        clippy::todo,
        clippy::unchecked_time_subtraction,
        clippy::undocumented_unsafe_blocks,
        clippy::unwrap_used
    )
)]

pub mod edit;
pub mod embed;
#[cfg(feature = "excalidraw")]
pub mod excalidraw;
mod from_html;
pub mod github;
pub mod highlight;
mod html;
mod html_block;
pub mod imgsize;
mod inline;
#[cfg(feature = "kanban")]
pub mod kanban;
pub mod live;
pub mod math;
pub mod model;
mod offsets;
pub mod parse;
mod sections;
mod spaced;
pub mod table;
pub mod to_html;
pub mod typst_out;

pub fn emoji_shortcodes() -> impl Iterator<Item = (&'static str, &'static str)> {
    emojis::iter().flat_map(|e| e.shortcodes().map(move |c| (c, e.as_str())))
}

pub use edit::*;
pub use from_html::{
    html_file_to_markdown, html_matches_text, html_to_markdown, html_to_markdown_with,
    plain_bullets,
};
pub use highlight::{
    HlSpan, IncrementalHighlighter, Tok, WindowHighlighter, diff_texts, highlight,
};
pub use html::{RemoteEmbed, inline_html, inline_style, remote_embed, set_inline_html, url_host};
pub use imgsize::{ImageSize, Width};
pub use inline::set_excalidraw;
pub use model::*;
pub use offsets::shown_sources;
pub use parse::parse;
pub use sections::{IncrementalParser, parse_head};
pub use spaced::spaced_dest;
