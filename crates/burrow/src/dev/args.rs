//! Developer command line (milestone 2 only; milestone 3 replaces it with
//! the vault UI). Pure, so it is unit-tested without a display.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `--dev-open FILE`: show one note in the live editor.
    Open,
    /// `--bench FILE`: print timings (TEST-03) and quit.
    Bench,
    /// `--nav FILE`: drive cursor movement and copy via GTK signals, print
    /// the path the cursor took, and quit.
    Nav,
    /// `--fidelity FILE`: run the TEST-02 checks, print PASS/FAIL, and exit
    /// non-zero on any failure.
    Fidelity,
    /// `--bindings FILE`: print the editor view's built-in key bindings
    /// (the §14 binding audit) and quit.
    Bindings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevArgs {
    pub mode: Mode,
    pub file: PathBuf,
    /// Start with Show Markdown Syntax on (ED-06).
    pub raw: bool,
    /// Place the cursor at `LINE:COL` (GTK line, byte in line).
    pub cursor: Option<(i32, i32)>,
    /// Scroll so this line is at the top, after layout.
    pub scroll: Option<i32>,
    /// Force the dark (`Some(true)`) or light style instead of the system's.
    pub dark: Option<bool>,
    /// Add the ED-24 spike's fake properties row to the note header.
    pub header_spike: bool,
    /// With `--header-spike`, run the focus/typing/popover probe and print it.
    pub probe: bool,
    /// Insert a table at the cursor once the window shows (ED-14), as the
    /// insert menu will.
    pub insert_table: bool,
    /// Insert a callout at the cursor once the window shows, with the
    /// Callout Type picker open (ED-15), as the insert menu will.
    pub insert_callout: bool,
}

pub const USAGE: &str = "usage: burrow (--dev-open | --bench | --nav | --fidelity | --bindings) FILE \
[--raw] [--cursor LINE:COL] [--scroll LINE] [--dark | --light] [--header-spike [--probe]] \
[--insert-table] [--insert-callout]";

fn mode_of(flag: &str) -> Option<Mode> {
    match flag {
        "--dev-open" => Some(Mode::Open),
        "--bench" => Some(Mode::Bench),
        "--nav" => Some(Mode::Nav),
        "--fidelity" => Some(Mode::Fidelity),
        "--bindings" => Some(Mode::Bindings),
        _ => None,
    }
}

/// Whether `flag` starts a developer mode.
pub fn is_mode_flag(flag: &str) -> bool {
    mode_of(flag).is_some()
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String> {
    let mut mode = None;
    let mut file = None;
    let mut out = DevArgs {
        mode: Mode::Open,
        file: PathBuf::new(),
        raw: false,
        cursor: None,
        scroll: None,
        dark: None,
        header_spike: false,
        probe: false,
        insert_table: false,
        insert_callout: false,
    };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        if let Some(m) = mode_of(&a) {
            if mode.replace(m).is_some() {
                return Err("only one mode may be given".into());
            }
            file = Some(it.next().ok_or_else(|| format!("{a} needs a FILE"))?);
            continue;
        }
        match a.as_str() {
            "--raw" => out.raw = true,
            "--dark" => out.dark = Some(true),
            "--light" => out.dark = Some(false),
            "--header-spike" => out.header_spike = true,
            "--probe" => out.probe = true,
            "--insert-table" => out.insert_table = true,
            "--insert-callout" => out.insert_callout = true,
            "--scroll" => {
                let v = it.next().ok_or("--scroll needs LINE")?;
                out.scroll = Some(v.parse().map_err(|_| format!("bad line {v:?}"))?);
            }
            "--cursor" => {
                let v = it.next().ok_or("--cursor needs LINE:COL")?;
                let (l, c) = v.split_once(':').ok_or("--cursor needs LINE:COL")?;
                let l = l.parse().map_err(|_| format!("bad line {l:?}"))?;
                let c = c.parse().map_err(|_| format!("bad column {c:?}"))?;
                out.cursor = Some((l, c));
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    out.mode = mode.ok_or("no mode given")?;
    out.file = PathBuf::from(file.ok_or("no FILE given")?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<DevArgs, String> {
        parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn dev_open_with_options() {
        let a = p("--dev-open n.md --cursor 3:4 --raw --scroll 10 --dark --header-spike").unwrap();
        assert_eq!(a.mode, Mode::Open);
        assert_eq!(a.file, PathBuf::from("n.md"));
        assert_eq!(a.cursor, Some((3, 4)));
        assert!(a.raw && a.header_spike);
        assert_eq!(a.scroll, Some(10));
        assert_eq!(a.dark, Some(true));
    }

    #[test]
    fn probe_is_a_separate_flag() {
        let a = p("--dev-open n.md --header-spike").unwrap();
        assert!(a.header_spike && !a.probe);
        let a = p("--dev-open n.md --header-spike --probe").unwrap();
        assert!(a.header_spike && a.probe);
    }

    #[test]
    fn insert_table_is_a_flag() {
        assert!(!p("--dev-open n.md").unwrap().insert_table);
        assert!(
            p("--dev-open n.md --cursor 3:0 --insert-table")
                .unwrap()
                .insert_table
        );
    }

    #[test]
    fn insert_callout_is_a_flag() {
        assert!(!p("--dev-open n.md").unwrap().insert_callout);
        assert!(
            p("--dev-open n.md --cursor 3:0 --insert-callout")
                .unwrap()
                .insert_callout
        );
    }

    #[test]
    fn each_mode_takes_a_file() {
        assert_eq!(p("--bench b.md").unwrap().mode, Mode::Bench);
        assert_eq!(p("--nav b.md").unwrap().mode, Mode::Nav);
        assert_eq!(p("--fidelity b.md").unwrap().mode, Mode::Fidelity);
        assert_eq!(p("--bindings b.md").unwrap().mode, Mode::Bindings);
        assert!(p("--bench").is_err());
    }

    #[test]
    fn rejects_nonsense() {
        assert!(p("").is_err());
        assert!(p("--dev-open a.md --bench b.md").is_err());
        assert!(p("--dev-open a.md --cursor 3").is_err());
        assert!(p("--dev-open a.md --frobnicate").is_err());
    }
}
