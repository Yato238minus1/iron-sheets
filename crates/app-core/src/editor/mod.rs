pub mod action;
pub mod autoclose;
pub mod buffer;
pub mod find_model;
pub mod history;
pub mod ime;
pub mod math_complete;
#[cfg(test)]
mod model_tests;
pub mod motion;
pub mod multi;
pub mod selection;
mod surfaces;
pub mod transaction;
pub mod wiki_model;

pub fn floor_boundary(text: &str, b: usize) -> usize {
    text.floor_char_boundary(b)
}
