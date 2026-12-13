//! Compile the GSettings schema into OUT_DIR so a dev build (`cargo run`, the
//! Xvfb container) finds it without installing anything (spec §12).
use std::path::Path;
use std::process::Command;

fn main() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let schema = data.join("tech.benpaulsen.Burrow.gschema.xml");
    println!("cargo:rerun-if-changed={}", schema.display());
    // i18n.rs bakes the locale directory in from this (the Makefile sets it).
    println!("cargo:rerun-if-env-changed=BURROW_LOCALEDIR");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("schemas");
    std::fs::create_dir_all(&out).unwrap();
    // glib-compile-schemas compiles every *.gschema.xml in a folder; copy
    // ours alone so stray files can't break the build.
    std::fs::copy(&schema, out.join("tech.benpaulsen.Burrow.gschema.xml")).unwrap();
    match Command::new("glib-compile-schemas")
        .arg("--strict")
        .arg(&out)
        .status()
    {
        Ok(s) if s.success() => {}
        // A malformed schema is a bug: fail the build.
        Ok(s) => panic!("glib-compile-schemas failed: {s}"),
        // Not installed (Debian splits it into libglib2.0-bin): the app falls
        // back to the installed schema at runtime.
        Err(e) => {
            println!("cargo:warning=glib-compile-schemas not run ({e}); using the installed schema")
        }
    }
}
