//! Write the editor fixtures: `cargo run -p burrow-core --example fixtures -- DIR`.
//! Writes `r1.md`, `spacing.md`, `long-5000.md`, `code-60x138.md` (60 python blocks of 138 dense lines, the ED-20 stress case) and `big-1mb.md` into DIR (TEST-02, TEST-03),
//! and the PERF-05 vault (5,000 notes, seed 1) into `target/fixture-vault`, apart from DIR.

use std::path::Path;

use burrow_core::fixture::{
    EOF_CALLOUT_NOTE, EOF_QUOTE_NOTE, SPACING_NOTE, code_note, long_note, r1_note, sized_note,
    write_fixture_vault,
};

fn main() -> std::io::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or("target/fixtures".into()));
    std::fs::create_dir_all(dir.join("attachments"))?;
    std::fs::write(dir.join("r1.md"), r1_note())?;
    std::fs::write(dir.join("spacing.md"), SPACING_NOTE)?;
    std::fs::write(dir.join("eof-quote.md"), EOF_QUOTE_NOTE)?;
    std::fs::write(dir.join("eof-callout.md"), EOF_CALLOUT_NOTE)?;
    std::fs::write(dir.join("long-5000.md"), long_note(5000))?;
    std::fs::write(dir.join("code-60x138.md"), code_note(60, 138))?;
    std::fs::write(dir.join("big-1mb.md"), sized_note(1 << 20))?;
    // Not under `dir`: fidelity runs point at `dir` and must never index it.
    write_fixture_vault(Path::new("target/fixture-vault"), 5000, 1)?;
    println!("wrote {}", dir.display());
    Ok(())
}
