use std::fs::File;
#[cfg(test)]
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
#[cfg(test)]
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandleEx,
};

#[cfg(test)]
pub(crate) fn wide(path: &Path) -> Vec<u16> {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut w: Vec<u16> = path.as_os_str().encode_wide().collect();
    let slash = u16::from(b'\\');
    if w.len() >= 248 && !w.starts_with(&[slash, slash, u16::from(b'?'), slash]) {
        let (skip, prefix) = if w.starts_with(&[slash, slash]) {
            (2, r"\\?\UNC\")
        } else {
            (0, r"\\?\")
        };
        w.splice(..skip, prefix.encode_utf16());
    }
    w.push(0);
    w
}

pub(crate) fn attributes(file: &File) -> Option<u32> {
    let mut info = FILE_BASIC_INFO::default();
    // SAFETY: the handle is open and `info` is the type and size FileBasicInfo fills.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&raw mut info).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )
    };
    (ok != 0).then_some(info.FileAttributes)
}
