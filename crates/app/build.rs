use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run_tool(program: &str, args: &[&OsStr]) -> bool {
    Command::new(program)
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

fn compile_res(rc_path: &Path, res_path: &Path) -> bool {
    let rc = rc_path.as_os_str();
    let res = res_path.as_os_str();
    if run_tool("llvm-rc", &[OsStr::new("/fo"), res, rc]) {
        return true;
    }
    if run_tool("rc", &[OsStr::new("/nologo"), OsStr::new("/fo"), res, rc]) {
        return true;
    }
    for windres in ["x86_64-w64-mingw32-windres", "windres"] {
        if run_tool(
            windres,
            &[
                OsStr::new("-J"),
                OsStr::new("rc"),
                OsStr::new("-O"),
                OsStr::new("res"),
                OsStr::new("-i"),
                rc,
                OsStr::new("-o"),
                res,
            ],
        ) {
            return true;
        }
    }
    false
}

fn compile_gnu(rc_path: &Path, obj_path: &Path) -> bool {
    let rc = rc_path.as_os_str();
    let obj = obj_path.as_os_str();
    for windres in ["x86_64-w64-mingw32-windres", "windres"] {
        if run_tool(
            windres,
            &[
                OsStr::new("-J"),
                OsStr::new("rc"),
                OsStr::new("-O"),
                OsStr::new("coff"),
                OsStr::new("-i"),
                rc,
                OsStr::new("-o"),
                obj,
            ],
        ) {
            return true;
        }
    }
    false
}

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(manifest_dir) = env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from) else {
        return;
    };
    let Some(out_dir) = env::var_os("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let icon_rel = manifest_dir.join("../../assets/icon.ico");
    let icon_abs = match std::path::absolute(&icon_rel) {
        Ok(p) => p,
        Err(e) => {
            println!("cargo:warning=failed to resolve icon.ico path: {e}");
            return;
        }
    };
    if !icon_abs.is_file() {
        println!(
            "cargo:warning=missing Windows icon at {}",
            icon_abs.display()
        );
        return;
    }
    let escaped = icon_abs
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let rc_path = out_dir.join("icon.rc");
    if let Err(e) = fs::write(&rc_path, format!("1 ICON \"{escaped}\"\n")) {
        println!("cargo:warning=failed to write icon.rc: {e}");
        return;
    }
    let is_gnu = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    if is_gnu {
        let obj_path = out_dir.join("icon.o");
        if compile_gnu(&rc_path, &obj_path) {
            println!(
                "cargo:rustc-link-arg-bin=iron-sheets={}",
                obj_path.display()
            );
            return;
        }
    } else {
        let res_path = out_dir.join("icon.res");
        if compile_res(&rc_path, &res_path) {
            println!(
                "cargo:rustc-link-arg-bin=iron-sheets={}",
                res_path.display()
            );
            return;
        }
    }
    println!(
        "cargo:warning=no Windows resource compiler (llvm-rc, rc, windres) succeeded; exe icon skipped"
    );
}
