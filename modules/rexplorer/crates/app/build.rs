// Smooth Liquid edition. Modified by Startupingarage on 2026-12-27. See ORIGIN.md.

fn main() {
    println!("cargo:rerun-if-changed=app.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-env-changed=WINDRES");
    winresource::WindowsResource::new()
        .set_icon("app.ico")
        .set_manifest_file("app.manifest")
        .set("ProductName", "Smooth Liquid")
        .set("FileDescription", "rexplorer for Smooth Liquid")
        .set("LegalCopyright", "Diego Palacios (MIT), Smooth Liquid contributors (GPL-3.0-only)")
        .compile().expect("Windows resource compiler required");
}
