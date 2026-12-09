use std::path::Path;

#[cfg(any(windows, test))]
fn screen_to_ui(cursor_px: egui::Pos2, inner: egui::Rect, ppp: f32) -> egui::Pos2 {
    (cursor_px.to_vec2() / ppp).to_pos2() - inner.min.to_vec2()
}

#[cfg(any(windows, test))]
fn drop_own(raw: &mut egui::RawInput, own: &Path) {
    raw.dropped_files.retain(|f| f.path() != own);
    raw.hovered_files.retain(|f| f.path.as_deref() != Some(own));
}

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::System::Ole::DROPEFFECT_COPY;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows_sys::Win32::UI::Shell::{
        ILClone, ILFindLastID, ILFree, ILRemoveLastID, SHCreateDataObject, SHDoDragDrop,
        SHParseDisplayName,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    use windows_sys::core::{GUID, IUnknown_Vtbl};

    const IID_IDATAOBJECT: GUID = GUID::from_u128(0x0000010e_0000_0000_c000_000000000046);

    static RELEASED: AtomicBool = AtomicBool::new(false);
    static OWN: Mutex<Option<(PathBuf, Instant)>> = Mutex::new(None);
    const OWN_FOR: Duration = Duration::from_secs(1);

    fn cursor() -> Option<egui::Pos2> {
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: `pt` is a valid, writable POINT for the duration of the call.
        (unsafe { GetCursorPos(&mut pt) } != 0).then(|| egui::pos2(pt.x as f32, pt.y as f32))
    }

    fn window(raw: &egui::RawInput, zoom: f32) -> Option<(egui::Rect, f32)> {
        let v = raw.viewport();
        Some((v.inner_rect?, v.native_pixels_per_point? * zoom))
    }

    pub fn pointer(ctx: &egui::Context, raw: &egui::RawInput) -> Option<egui::Pos2> {
        let (inner, ppp) = window(raw, ctx.zoom_factor())?;
        Some(super::screen_to_ui(cursor()?, inner, ppp))
    }

    pub fn fix_input(ctx: &egui::Context, raw: &mut egui::RawInput) {
        if RELEASED.swap(false, Ordering::Relaxed) {
            let pos = pointer(ctx, raw).unwrap_or_default();
            raw.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
        if let Ok(mut own) = OWN.lock() {
            match own.as_ref() {
                Some((p, t)) if t.elapsed() < OWN_FOR => super::drop_own(raw, p),
                Some(_) => *own = None,
                None => {}
            }
        }
        if raw.hovered_files.is_empty() && raw.dropped_files.is_empty() {
            return;
        }
        if let Some(p) = pointer(ctx, raw) {
            raw.events.push(egui::Event::PointerMoved(p));
        }
        if !raw.hovered_files.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    pub fn outside(ctx: &egui::Context) -> bool {
        let (Some(c), Some(inner)) = (cursor(), ctx.input(|i| i.viewport().inner_rect)) else {
            return false;
        };
        let ppp = ctx.pixels_per_point();
        !inner.contains((c.to_vec2() / ppp).to_pos2())
    }

    pub fn drag_out(path: &Path) -> Result<(), String> {
        let abs = std::path::absolute(path).map_err(|e| e.to_string())?;
        let wide: Vec<u16> = abs
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        let mut full: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `wide` is NUL-terminated and outlives the call; `full` receives a PIDL we free below.
        let hr = unsafe {
            SHParseDisplayName(
                wide.as_ptr(),
                std::ptr::null_mut(),
                &mut full,
                0,
                std::ptr::null_mut(),
            )
        };
        if hr < 0 || full.is_null() {
            return Err(format!("SHParseDisplayName failed ({hr:#x})"));
        }
        // SAFETY: `full` is a valid absolute PIDL; ILClone copies it, ILRemoveLastID trims the copy to the parent folder.
        let parent = unsafe { ILClone(full) };
        let result = if parent.is_null() {
            Err("ILClone failed".to_string())
        } else {
            // SAFETY: `parent` is our own copy; `child` points into `full`, which stays alive until ILFree below.
            unsafe {
                ILRemoveLastID(parent);
                let child: *const ITEMIDLIST = ILFindLastID(full);
                let mut obj: *mut core::ffi::c_void = std::ptr::null_mut();
                let hr = SHCreateDataObject(
                    parent,
                    1,
                    &child,
                    std::ptr::null_mut(),
                    &IID_IDATAOBJECT,
                    &mut obj,
                );
                let r = if hr < 0 || obj.is_null() {
                    Err(format!("SHCreateDataObject failed ({hr:#x})"))
                } else {
                    let mut effect = 0;
                    let hr = SHDoDragDrop(
                        GetActiveWindow(),
                        obj,
                        std::ptr::null_mut(),
                        DROPEFFECT_COPY,
                        &mut effect,
                    );
                    RELEASED.store(true, Ordering::Relaxed);
                    if let Ok(mut own) = OWN.lock() {
                        *own = Some((abs, Instant::now()));
                    }
                    let vtbl = *(obj as *const *const IUnknown_Vtbl);
                    ((*vtbl).Release)(obj);
                    if hr < 0 {
                        Err(format!("SHDoDragDrop failed ({hr:#x})"))
                    } else {
                        Ok(())
                    }
                };
                ILFree(parent);
                r
            }
        };
        // SAFETY: `full` came from SHParseDisplayName and is freed exactly once.
        unsafe { ILFree(full) };
        result
    }
}

#[cfg(windows)]
pub use imp::fix_input;

pub fn outside(ctx: &egui::Context) -> bool {
    #[cfg(windows)]
    return imp::outside(ctx);
    #[cfg(not(windows))]
    ctx.pointer_latest_pos()
        .is_some_and(|p| !ctx.content_rect().contains(p))
}

pub fn drag_out(path: &Path) -> Option<Result<(), String>> {
    #[cfg(windows)]
    return Some(imp::drag_out(path));
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct F(std::path::PathBuf);

    impl egui::DroppedFile for F {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn the_file_dragged_out_is_not_taken_back_as_an_os_drop() {
        let (own, other) = (Path::new("/n/a.md"), Path::new("/n/b.md"));
        let mut raw = egui::RawInput {
            dropped_files: vec![
                std::sync::Arc::new(F(own.into())),
                std::sync::Arc::new(F(other.into())),
            ],
            hovered_files: vec![egui::HoveredFile {
                path: Some(own.into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        drop_own(&mut raw, own);
        let left: Vec<&Path> = raw.dropped_files.iter().map(|f| f.path()).collect();
        assert_eq!(left, [other]);
        assert!(raw.hovered_files.is_empty());
    }

    #[test]
    fn screen_pixels_map_to_window_points() {
        let inner = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(800.0, 600.0));
        assert_eq!(
            screen_to_ui(egui::pos2(300.0, 200.0), inner, 1.0),
            egui::pos2(200.0, 150.0)
        );
        assert_eq!(
            screen_to_ui(egui::pos2(400.0, 300.0), inner, 2.0),
            egui::pos2(100.0, 100.0)
        );
    }
}
