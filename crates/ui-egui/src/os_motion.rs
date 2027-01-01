pub fn animations_enabled() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut on: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL into the pointer, which is `on`.
        let read = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0)
        };
        read == 0 || on != 0
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn high_contrast() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETHIGHCONTRAST, SystemParametersInfoW,
        };
        let size = size_of::<HIGHCONTRASTW>() as u32;
        let mut c = HIGHCONTRASTW {
            cbSize: size,
            ..Default::default()
        };
        // SAFETY: SPI_GETHIGHCONTRAST fills the struct behind the pointer, whose size is in cbSize.
        let read =
            unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, (&raw mut c).cast(), 0) };
        read != 0 && c.dwFlags & HCF_HIGHCONTRASTON != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}
