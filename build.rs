//! Embeds the Windows icon, version info and manifest into the executable.
//!
//! Explicitly runs `windres` (GNU toolchains) or `rc.exe` (MSVC, located via
//! vswhere) with the working directory set to `assets/`, so relative file
//! names inside `app.rc` resolve identically on every machine and in CI.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let assets = Path::new("assets");

    if target.contains("gnu") {
        let object = out_dir.join("q-converter-resource.o");
        for tool in ["windres", "x86_64-w64-mingw32-windres"] {
            let ok = Command::new(tool)
                .current_dir(assets)
                .args(["--input", "app.rc", "--output-format=coff"])
                .arg("--output")
                .arg(&object)
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
            if ok {
                println!("cargo:rustc-link-arg={}", object.display());
                return;
            }
        }
        println!("cargo:warning=windres not found: exe icon/version resources were skipped");
    } else if target.contains("msvc") {
        let resource = out_dir.join("q-converter-resource.res");
        let mut tools: Vec<PathBuf> = Vec::new();
        if let Some(rc) = find_msvc_rc() {
            tools.push(rc);
        }
        tools.push(PathBuf::from("rc.exe"));

        for tool in tools {
            let ok = Command::new(&tool)
                .current_dir(assets)
                .args(["/nologo", "/fo"])
                .arg(&resource)
                .arg("app.rc")
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
            if ok {
                println!("cargo:rustc-link-arg={}", resource.display());
                return;
            }
        }
        println!("cargo:warning=rc.exe not found: exe icon/version resources were skipped");
    }
}

/// Locate the newest `rc.exe` of a Visual Studio C++ installation.
fn find_msvc_rc() -> Option<PathBuf> {
    let vswhere =
        PathBuf::from(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    let output = Command::new(vswhere)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ])
        .output()
        .ok()?;
    let install = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if install.is_empty() {
        return None;
    }

    let tools_dir = PathBuf::from(install).join("VC").join("Tools").join("MSVC");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(tools_dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    versions.sort();

    for version in versions.iter().rev() {
        for host in ["Hostx64/x64", "Hostx64/x86", "Hostx86/x64"] {
            let candidate = version.join("bin").join(host).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
