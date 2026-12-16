//! Path helpers shared by the app: a path as shown to the user, and which
//! file or folder is at a path.

use relm4::gtk::glib;
use std::path::Path;

/// A path for showing: the home folder as `~` (board F2).
pub fn tilde(path: &Path) -> String {
    tilde_in(path, &glib::home_dir())
}

fn tilde_in(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Which file or folder is at `path` (device and inode; the link itself, not
/// its target): a question that was open for a while checks that the answer
/// still means the same item.
pub fn ident(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path)
        .ok()
        .map(|m| (m.dev(), m.ino()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_becomes_a_tilde() {
        let home = Path::new("/home/ben");
        assert_eq!(
            tilde_in(Path::new("/home/ben/Documents/Notes"), home),
            "~/Documents/Notes"
        );
        assert_eq!(tilde_in(Path::new("/home/ben"), home), "~");
        assert_eq!(
            tilde_in(Path::new("/home/bennett/x"), home),
            "/home/bennett/x"
        );
        assert_eq!(tilde_in(Path::new("/srv/notes"), home), "/srv/notes");
    }

    #[test]
    fn an_item_is_known_by_device_and_inode() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        std::fs::write(&a, "x").unwrap();
        let asked = ident(&a);
        assert!(asked.is_some());
        assert_eq!(ident(&a), asked);
        std::fs::remove_file(&a).unwrap();
        assert_eq!(ident(&a), None);
    }
}
