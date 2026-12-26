use std::{env, path::Path, process::Command};

fn main() {
    // Build only the desktop package with Node. Cargo handles core/CLI alone.
    let ui = Path::new("../../ui");
    for input in [
        "src",
        "public",
        "index.html",
        "package.json",
        "package-lock.json",
        "vite.config.ts",
        "tsconfig.json",
    ] {
        println!("cargo:rerun-if-changed={}", ui.join(input).display());
    }
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let status = Command::new(npm)
        .current_dir(ui)
        .env(
            "VITE_FORGE3D_PLATFORM",
            env::var("CARGO_CFG_TARGET_OS").unwrap(),
        )
        .args(["run", "build"])
        .status()
        .expect("Install Node.js and npm to build Forge3D Desktop");
    assert!(
        status.success(),
        "UI build failed. Run npm --prefix ui ci from the repository root."
    );
    tauri_build::build()
}
