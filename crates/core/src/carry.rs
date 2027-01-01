use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Security::{
    ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, GetAce, GetFileSecurityW,
    GetSecurityDescriptorControl, GetSecurityDescriptorDacl, INHERITED_ACE, PSECURITY_DESCRIPTOR,
    SE_DACL_AUTO_INHERIT_REQ, SE_DACL_AUTO_INHERITED, SE_DACL_PROTECTED, SetFileSecurityW,
    SetSecurityDescriptorControl,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_BASIC_INFO, FileBasicInfo, FindClose, FindFirstStreamW, FindNextStreamW,
    FindStreamInfoStandard, GetFileInformationByHandleEx, WIN32_FIND_STREAM_DATA,
};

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

fn named_streams(path: &Path) -> Vec<OsString> {
    let name = wide(path);
    let mut data = WIN32_FIND_STREAM_DATA::default();
    let found = (&raw mut data).cast();
    let mut out = Vec::new();
    // SAFETY: `name` is NUL-terminated and `found` points at a WIN32_FIND_STREAM_DATA, the type the
    // standard info level fills.
    let find = unsafe { FindFirstStreamW(name.as_ptr(), FindStreamInfoStandard, found, 0) };
    if find == INVALID_HANDLE_VALUE {
        return out;
    }
    loop {
        let len = data.cStreamName.iter().position(|&c| c == 0).unwrap_or(0);
        let stream = OsString::from_wide(&data.cStreamName[..len]);
        if stream != "::$DATA" {
            out.push(stream);
        }
        // SAFETY: `find` is the open search handle and `data` is valid for writes.
        if unsafe { FindNextStreamW(find, (&raw mut data).cast()) } == 0 {
            break;
        }
    }
    // SAFETY: `find` came from FindFirstStreamW and is closed once.
    unsafe { FindClose(find) };
    out
}

fn copy_stream(from: &Path, to: &Path, stream: &OsString) -> io::Result<()> {
    let at = |p: &Path| {
        let mut s = p.as_os_str().to_owned();
        s.push(stream);
        s
    };
    let mut source = File::open(at(from))?;
    let mut target = File::create(at(to))?;
    io::copy(&mut source, &mut target)?;
    match target.sync_all() {
        Err(e) if !crate::textio::cannot_flush(&e) => Err(e),
        _ => Ok(()),
    }
}

fn copy_access_rules(from: &Path, to: &Path) {
    let from = wide(from);
    let mut buf = vec![0u64; 128];
    let mut len = 0;
    let query = |buf: &mut Vec<u64>, len: &mut u32| {
        let size = (buf.len() * 8) as u32;
        let out = buf.as_mut_ptr().cast();
        // SAFETY: `out` points at `size` writable, aligned bytes and `from` is NUL-terminated.
        unsafe { GetFileSecurityW(from.as_ptr(), DACL_SECURITY_INFORMATION, out, size, len) != 0 }
    };
    let mut read = query(&mut buf, &mut len);
    if !read && len as usize > buf.len() * 8 {
        buf = vec![0u64; (len as usize).div_ceil(8)];
        read = query(&mut buf, &mut len);
    }
    let sd: PSECURITY_DESCRIPTOR = buf.as_mut_ptr().cast();
    let (mut control, mut revision) = (0, 0);
    let (mut present, mut defaulted) = (0, 0);
    let mut dacl: *mut ACL = null_mut();
    // SAFETY: `sd` is a descriptor GetFileSecurityW filled; the other pointers are local variables.
    let read = read
        && unsafe {
            GetSecurityDescriptorControl(sd, &mut control, &mut revision) != 0
                && GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) != 0
        };
    if !read || present == 0 {
        return;
    }
    // SAFETY: a non-null `dacl` points into `buf`, which GetFileSecurityW filled.
    let count = unsafe { dacl.as_ref() }.map_or(0, |a| u32::from(a.AceCount));
    let own_rule = (0..count).any(|i| {
        let mut ace = null_mut();
        // SAFETY: `i` is below the ACE count of `dacl`, and every ACE starts with an ACE_HEADER.
        unsafe {
            GetAce(dacl, i, &mut ace) != 0
                && u32::from((*ace.cast::<ACE_HEADER>()).AceFlags) & INHERITED_ACE == 0
        }
    });
    if control & SE_DACL_PROTECTED == 0 && !own_rule && !dacl.is_null() {
        return;
    }
    let to = wide(to);
    // SAFETY: `sd` is the descriptor read above and `to` is NUL-terminated.
    unsafe {
        if control & SE_DACL_AUTO_INHERITED != 0 {
            SetSecurityDescriptorControl(sd, SE_DACL_AUTO_INHERIT_REQ, SE_DACL_AUTO_INHERIT_REQ);
        }
        SetFileSecurityW(to.as_ptr(), DACL_SECURITY_INFORMATION, sd);
    }
}

pub(crate) fn carry_over(old: &Path, new: &Path) -> bool {
    let streams = named_streams(old);
    for stream in &streams {
        let _ = copy_stream(old, new, stream);
    }
    copy_access_rules(old, new);
    !streams.is_empty()
}
