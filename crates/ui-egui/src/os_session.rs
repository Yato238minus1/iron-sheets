use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::WM_QUERYENDSESSION;

static UNSAVED: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicBool = AtomicBool::new(false);
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

unsafe extern "system" fn proc(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_QUERYENDSESSION {
        if UNSAVED.load(Ordering::Relaxed) {
            let text = iron_sheets_app_core::i18n::tr("Some notes are not saved yet");
            let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
            // SAFETY: called on the thread of this window; the text ends with a zero and outlives the call.
            unsafe { ShutdownBlockReasonCreate(window, text.as_ptr()) };
            ASKED.store(true, Ordering::Relaxed);
            if let Some(ctx) = CONTEXT.get() {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            return 0;
        }
        // SAFETY: as above; without a reason the call does nothing.
        unsafe { ShutdownBlockReasonDestroy(window) };
    }
    // SAFETY: the arguments are the ones Windows gave this procedure.
    unsafe { DefSubclassProc(window, message, w, l) }
}

fn watch(window: HWND) -> bool {
    // SAFETY: the window belongs to this thread and `proc` lives as long as the program.
    unsafe { SetWindowSubclass(window, Some(proc), 1, 0) != 0 }
}

pub fn attach(frame: &eframe::Frame, ctx: &egui::Context) {
    if CONTEXT.get().is_some() {
        return;
    }
    if let Ok(RawWindowHandle::Win32(h)) = frame.window_handle().map(|h| h.as_raw())
        && watch(h.hwnd.get() as HWND)
    {
        let _ = CONTEXT.set(ctx.clone());
    }
}

pub fn end_asked(unsaved: bool) -> bool {
    UNSAVED.store(unsaved, Ordering::Relaxed);
    ASKED.swap(false, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW,
    };

    #[test]
    fn windows_waits_only_while_notes_are_unsaved() {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        // SAFETY: a hidden window of a system class, used and destroyed on this thread.
        unsafe {
            let none = std::ptr::null_mut();
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                none,
                none,
                none,
                std::ptr::null(),
            );
            assert!(!window.is_null() && watch(window));
            let may_end = || SendMessageW(window, WM_QUERYENDSESSION, 0, 0) != 0;
            assert!(!end_asked(false));
            assert!(may_end());
            assert!(!end_asked(true), "nothing was asked for");
            assert!(!may_end());
            assert!(end_asked(true), "the app gets to ask");
            assert!(!end_asked(false), "once");
            assert!(may_end());
            DestroyWindow(window);
        }
    }
}
