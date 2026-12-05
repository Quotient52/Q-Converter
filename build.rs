//! Embeds the Windows application icon, version information and the
//! DPI/long-path aware manifest into the produced executable.
//!
//! `embed-resource` picks `windres` for the GNU toolchain and `rc.exe`
//! (located through vswhere) for MSVC, so the same script works on every
//! Windows build (local MSYS2, Visual Studio, GitHub Actions).

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_resource::compile("assets/app.rc", embed_resource::NONE);
    }
}
