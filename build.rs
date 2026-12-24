// Vite's output is embedded in both debug and release binaries. Keep a fresh
// checkout buildable with Cargo alone, and skip Node entirely on Rust edits.
use std::{fs, path::Path, process::Command};

fn npm(args: &[&str]) {
    let status = Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" })
        .env(
            "VITE_FORGE3D_PLATFORM",
            std::env::var("CARGO_CFG_TARGET_OS").unwrap(),
        )
        .current_dir("web")
        .args(args)
        .status()
        .expect("Install Node.js and npm to build the Forge3D web UI");
    assert!(status.success(), "npm {} failed", args.join(" "));
}

fn main() {
    let sources = [
        "web/package.json",
        "web/package-lock.json",
        "web/tsconfig.json",
        "web/vite.config.ts",
        "web/index.html",
        "web/public",
        "web/src",
    ];
    for path in sources {
        println!("cargo:rerun-if-changed={path}");
    }
    let installed = Path::new("web/node_modules/.package-lock.json");
    let outdated = fs::metadata(installed)
        .and_then(|meta| meta.modified())
        .map(|stamp| {
            sources[..2]
                .iter()
                .any(|p| fs::metadata(p).unwrap().modified().unwrap() > stamp)
        })
        .unwrap_or(true);
    let vite = if cfg!(windows) { "vite.cmd" } else { "vite" };
    if outdated || !Path::new("web/node_modules/.bin").join(vite).is_file() {
        npm(&["ci", "--no-audit", "--no-fund"]);
    }
    // Isolate debug, release and standalone Vite builds. Watching the generated
    // HTML alongside the inputs would invalidate every incremental build.
    let output = format!("{}/web", std::env::var("OUT_DIR").unwrap());
    npm(&["run", "build", "--", "--outDir", &output, "--emptyOutDir"]);
}
