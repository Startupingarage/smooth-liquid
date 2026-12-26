// Smooth Liquid. Modified by Startupingarage on 2026-12-26. See CHANGES.md.
//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    println!("cargo:rerun-if-env-changed=WINDRES");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/smooth.ico")
        .set_manifest_file("res/smooth.manifest")
        .set("ProductName", "Smooth Liquid")
        .set("FileDescription", "Smooth Liquid")
        .set("LegalCopyright", "Smooth contributors and Startupingarage, GPL-3.0-only");
    // Setup uses TaskDialogIndirect, which needs the common-controls v6 manifest.
    r.compile().expect("Smooth Liquid needs a Windows resource compiler for its application manifest");
}
