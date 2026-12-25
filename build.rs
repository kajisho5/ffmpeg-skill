//! Builds the review page's planner (`crates/in-page`) for browsers and puts it where the page takes
//! it from. It needs the target `wasm32-unknown-unknown`; without it the program is whole except that
//! a page written with `--page` can be looked at but not edited, and says so.
//!
//! `FFMPEG_SKILL_IN_PAGE`: a planner built before, taken as it is; "none" for none; "needed": without one there
//! is no program. What is released is built so.
// it writes into the folder cargo gives it, before there is a program
#![allow(clippy::disallowed_methods)]

use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_SKILL_IN_PAGE");
    println!("cargo:rerun-if-changed=crates/editing");
    println!("cargo:rerun-if-changed=crates/in-page");
    println!("cargo:rerun-if-changed=build.rs");
    let folder = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let out = folder.join("in-page.wasm");
    let built = match env::var("FFMPEG_SKILL_IN_PAGE") {
        Ok(p) if p == "none" => None,
        Ok(p) if p == "needed" => {
            Some(build(&folder).expect("the review page's planner did not build"))
        }
        Ok(p) if !p.is_empty() => Some(PathBuf::from(p)),
        _ => build(&folder),
    };
    let bytes = built.and_then(|p| fs::read(p).ok()).unwrap_or_default();
    fs::write(out, bytes).expect("OUT_DIR can be written");
}

fn build(folder: &std::path::Path) -> Option<PathBuf> {
    const TARGET: &str = "wasm32-unknown-unknown";
    let target = folder.join("in-page");
    let done = Command::new(env::var_os("CARGO")?)
        .args([
            "build",
            "--package",
            "in-page",
            "--profile",
            "in-page",
            "--target",
            TARGET,
            "--target-dir",
        ])
        .arg(&target)
        // what this build was asked for is not what a browser needs
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .output()
        .ok()?;
    if !done.status.success() {
        let why = String::from_utf8_lossy(&done.stderr);
        let why = why
            .lines()
            .find(|l| l.starts_with("error"))
            .unwrap_or("it did not build");
        println!(
            "cargo:warning=pages written with --page cannot be edited: {why} (rustup target add {TARGET})"
        );
        return None;
    }
    Some(target.join(TARGET).join("in-page").join("in_page.wasm"))
}
