use std::{env, io, path::PathBuf, process::Command};

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=app.manifest");
    println!("cargo::rerun-if-changed=app.rc");
    println!("cargo::rerun-if-env-changed=WINDRES");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        return Err(io::Error::other("The GPUI development application currently requires the Windows GNU toolchain."));
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo did not supply OUT_DIR."))?).join("app-resources.o");
    let status = Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()))
        .args(["--input", "app.rc", "--output-format", "coff", "--output"])
        .arg(&output)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!("Cannot compile the Common Controls manifest: {status}")));
    }
    println!("cargo::rustc-link-arg={}", output.display());
    Ok(())
}
