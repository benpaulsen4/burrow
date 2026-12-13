//! Write the manual-check vault: `cargo run -q -p burrow-core --example test_vault -- DIR`.
//! Refuses a non-empty DIR.

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(dir) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("usage: test_vault DIR");
        return ExitCode::from(2);
    };
    if std::fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_some()) {
        eprintln!("{} is not empty; refusing to write into it", dir.display());
        return ExitCode::FAILURE;
    }
    let result =
        std::fs::create_dir_all(&dir).and_then(|()| burrow_core::fixture::write_test_vault(&dir));
    match result {
        Ok(()) => {
            println!("wrote {}", dir.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}: {e}", dir.display());
            ExitCode::FAILURE
        }
    }
}
