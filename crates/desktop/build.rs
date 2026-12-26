fn main() {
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
