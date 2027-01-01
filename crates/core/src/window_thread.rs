pub fn prefer_this_thread() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        };
        // SAFETY: the handle of the calling thread is always valid and needs no closing.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    }
}

#[cfg(all(test, windows))]
mod tests {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};

    #[test]
    fn only_the_window_thread_is_preferred() {
        let now = || {
            // SAFETY: the handle of the calling thread is always valid and needs no closing.
            unsafe { GetThreadPriority(GetCurrentThread()) }
        };
        let window = std::thread::spawn(move || {
            super::prefer_this_thread();
            (now(), std::thread::spawn(now).join().expect("thread"))
        });
        assert_eq!(window.join().expect("thread"), (1, 0));
    }
}
