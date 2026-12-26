fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/video/avfoundation.m");
        cc::Build::new()
            .file("src/video/avfoundation.m")
            .flag("-fobjc-arc")
            .flag("-Wno-deprecated-declarations")
            .compile("forge_video");
        for framework in [
            "AVFoundation",
            "CoreImage",
            "CoreVideo",
            "CoreMedia",
            "CoreGraphics",
            "Foundation",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=icons/forge3d.rc");
        println!("cargo:rerun-if-changed=icons/icon.ico");
        embed_resource::compile(
            "icons/forge3d.rc",
            embed_resource::ParamsIncludeDirs(["icons"]),
        )
        .manifest_required()
        .expect("compile the Forge3D application icon");
    }
}
