use std::cell::RefCell;
use std::path::PathBuf;

thread_local! {
    static CLIP: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) };
}

pub fn copy_files(paths: &[PathBuf]) -> Result<(), String> {
    CLIP.with_borrow_mut(|c| {
        let clip = match c {
            Some(clip) => clip,
            None => c.insert(arboard::Clipboard::new().map_err(|e| e.to_string())?),
        };
        clip.set().file_list(paths).map_err(|e| e.to_string())
    })
}

pub fn html() -> Option<String> {
    CLIP.with_borrow_mut(|c| {
        let clip = match c {
            Some(clip) => clip,
            None => c.insert(arboard::Clipboard::new().ok()?),
        };
        clip.get().html().ok()
    })
}
