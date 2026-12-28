// Smooth Liquid. Modified by Startupingarage on 2026-12-26. See CHANGES.md.
//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    file_manager();
    println!("cargo:rerun-if-changed=res");
    const MODULE: &str = "../../bundled/rexplorer/rexplorer.exe";
    println!("cargo:rerun-if-changed={MODULE}");
    let manager = std::fs::read(MODULE).expect("Build the Liquid file manager first with tools/Build.ps1");
    let id = b"Startupingarage.SmoothLiquid.Rexplorer";
    assert!(manager.windows(id.len()).any(|s| s == id), "Wrong file manager. Run tools/Build.ps1 to rebuild rexplorer for Liquid");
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

// An explicit local build of the file manager and the pinned portable release
// have separate payloads. In both cases the installer verifies the uncompressed
// length and SHA-256 before writing or launching any executable.
fn file_manager() {
    use std::{env, fs, path::PathBuf};
    println!("cargo:rerun-if-env-changed=SMOOTH_RF_PAYLOAD");
    let (path, sha, size) = if let Some(dir) = env::var_os("SMOOTH_RF_PAYLOAD") {
        let dir = PathBuf::from(dir);
        assert!(dir.is_absolute());
        let meta = dir.join("manager.txt");
        println!("cargo:rerun-if-changed={}", meta.display());
        let manifest = fs::read_to_string(meta).expect("Run tools/rustyfiles/Build.ps1");
        let fields: Vec<_> = manifest.split_whitespace().collect();
        assert_eq!(fields.len(), 3);
        assert_eq!(fields[0], "2b7940947639e814be8354182bf47145d4df56d2");
        assert!(fields[1].len() == 64 && fields[1].bytes().all(|c| c.is_ascii_hexdigit()));
        let size = fields[2].parse::<usize>().unwrap();
        assert!((10 << 20..=160 << 20).contains(&size));
        (dir.join("rustyfiles.deflate"), fields[1].to_owned(), size)
    } else {
        (PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../bundled/rustyfiles/rustyfiles.deflate"), "d9245089d7bd792e18105644f33e765b4066933cc46bef78004b845292a06cd4".to_owned(), 98_704_384)
    };
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rustc-env=SMOOTH_RF_PACKED={}", path.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("manager.rs");
    fs::write(out, format!("const SHA: &str = \"{sha}\";\nconst SIZE: usize = {size};\n")).unwrap();
}
