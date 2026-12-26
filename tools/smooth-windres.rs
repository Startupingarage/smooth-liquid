//! Local build helper for the standalone Rust distribution (no C preprocessor).
//! winresource emits a complete RC file with no headers, macros or conditionals.
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    process::Command,
};

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let Some(input) = args.last().map(Path::new).filter(|p| p.extension().is_some_and(|s| s == "rc")) {
        let rc = fs::read_to_string(input)?;
        if input.file_name().unwrap_or_default() != "main_res.rc" || rc.lines().map(str::trim).any(|s| s.starts_with('#') && s != "#pragma code_page(65001)") {
            return Err(io::Error::other("Need a C preprocessor for this resource file"));
        }
        return io::stdout().write_all(rc.as_bytes());
    }
    let exe = env::current_exe()?;
    let bin = env::var_os("SMOOTH_WINDRES_REAL").ok_or_else(|| io::Error::other("Set SMOOTH_WINDRES_REAL to the full windres.exe path"))?;
    let status = Command::new(bin).arg(format!("--preprocessor={}", exe.display())).args(args).status()?;
    std::process::exit(status.code().unwrap_or(1));
}
