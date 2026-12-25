fn main() {
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/tooly.ico");

    #[cfg(target_os = "windows")]
    {
        // Note: gpui-kit/gpui 0.3 embeds a baseline RT_MANIFEST (#1) via gpui.lib,
        // which would trigger CVTRES CVT1100 if winresource also emits RT_MANIFEST (#1).
        // We embed icon and PE version metadata here, and scripts/package-and-upload.ps1
        // stamps assets/app.manifest (requireAdministrator, PerMonitorV2, longPathAware,
        // SegmentHeap, Common-Controls v6) into tooly.exe using Windows SDK mt.exe.
        let mut res = winresource::WindowsResource::new();
        if std::path::Path::new("assets/tooly.ico").exists() {
            res.set_icon("assets/tooly.ico");
        }
        res.set("ProductName", "Tooly");
        res.set(
            "FileDescription",
            "Tooly - Native Windows Administration Suite",
        );
        res.set("LegalCopyright", "Copyright (c) 2026 Tooly Team");
        if let Err(err) = res.compile() {
            panic!("Failed to compile Windows resources: {err}");
        }
    }
}
