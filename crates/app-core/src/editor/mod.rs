pub mod action;
pub mod autoclose;
pub mod buffer;
pub mod find_model;
pub mod history;
pub mod math_complete;
pub mod ime;
#[cfg(test)]
mod model_tests;
pub mod motion;
pub mod multi;
pub mod selection;
pub mod transaction;
pub mod wiki_model;

pub fn floor_boundary(text: &str, b: usize) -> usize {
    text.floor_char_boundary(b)
}
