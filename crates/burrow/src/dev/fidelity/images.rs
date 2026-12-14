use crate::dev::harness::{Report, pump, settle, wait_for};
use crate::editor::LiveEditor;
use relm4::gtk;
use sourceview5::prelude::*;

/// ED-11: images decode off the main thread and show at their hinted size;
/// remote and missing ones show placeholders. Prints what it saw, so a
/// note without images (or without the fixture PNG) is visible in the log.
pub(super) fn images(ed: &LiveEditor, r: &mut Report) {
    pump(1000);
    let states = ed.image_states();
    if states.is_empty() {
        r.skip("images", "no images in this note");
        return;
    }
    for (i, (size, picture)) in states.iter().enumerate() {
        println!(
            "image {i}: {}x{} {}",
            size.0,
            size.1,
            if *picture { "picture" } else { "placeholder" }
        );
    }
    let sources = ed.with_model(|m| {
        m.widgets
            .iter()
            .filter_map(|w| match w {
                burrow_core::markdown::Widget::Image { source, .. } => Some(source.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    let remote_ok = sources.iter().zip(&states).all(|(s, (size, picture))| {
        !matches!(s, burrow_core::markdown::ImageSource::Remote(_))
            || (!picture && *size == (240, 60))
    });
    r.check(
        "remote images show a 240 x 60 placeholder",
        remote_ok,
        || format!("{states:?}"),
    );
    let local_ok = sources.iter().zip(&states).all(|(s, (_, picture))| {
        let exists = crate::editor::images::resolve(&ed.base_dir(), s).is_some_and(|p| p.exists());
        *picture == exists
    });
    r.check(
        "local images that exist show as pictures, others as placeholders",
        local_ok,
        || format!("{states:?}"),
    );
}

/// ED-11: a missing, failed or remote image is always a 240 x 60
/// placeholder, whatever its size hint or name length, as really allocated;
/// and an image on a last line with no trailing newline still fits (G7).
pub(super) fn placeholders(ed: &LiveEditor, r: &mut Report) {
    let long = "a-very-long-file-name-that-would-widen-the-placeholder-if-it-could.png";
    let note = format!(
        "# T\n\n![x|500]({long})\n\n![[{long}|400x90]]\n\n![r|300](https://example.com/{long})\n\ntext\n\n![[missing-last.png]]"
    );
    ed.load(&note);
    pump(600);
    settle(ed, r);
    let alloc = ed.image_allocations();
    r.check(
        "missing, embed and remote images allocate exactly 240 x 60",
        alloc.len() == 4 && alloc.iter().all(|a| *a == (240, 60)),
        || format!("{alloc:?}"),
    );
    let fits = ed.image_fits();
    r.check(
        "an image on the last line, with no trailing newline, fits its space",
        fits.len() == 4 && fits.iter().all(|f| *f),
        || format!("{fits:?}"),
    );
}

/// ED-11: a real image wider than the text
/// column is shown at the column's width with its ratio kept, and the image
/// resolver decides what a source points at (found, missing, remote).
pub(super) fn wide_image(ed: &LiveEditor, r: &mut Report) {
    use crate::editor::images::Located;
    use gtk::{gdk, glib};
    let path =
        std::env::temp_dir().join(format!("burrow-fidelity-wide-{}.png", std::process::id()));
    let (w, h) = (2000, 300);
    let pixels = glib::Bytes::from_owned(vec![0x80u8; (w * h * 4) as usize]);
    let texture =
        gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &pixels, (w * 4) as usize);
    if texture.save_to_png(&path).is_err() {
        r.check("a wide test image can be written", false, || {
            format!("{} isn't writable", path.display())
        });
        return;
    }
    let file = path.clone();
    ed.set_image_resolver(Box::new(move |source| {
        use burrow_core::markdown::ImageSource;
        Some(match source {
            ImageSource::Remote(_) => Located::Remote,
            ImageSource::Path(p) | ImageSource::Embed(p) if p.starts_with("gone") => {
                Located::Missing
            }
            _ => Located::File(file.clone()),
        })
    }));
    ed.load("# T\n\n![w](wide.png)\n\ntext\n\n![h|3000](wide.png)\n\n![[gone.png]]\n\n![r](https://e.com/x.png)\n");
    pump(800);
    settle(ed, r);
    let column = ed.view().width() - 2 * ed.view().column_margin();
    let states = ed.image_states();
    let allocated = ed.image_allocations();
    let capped = (column, (column as i64 * h as i64 / w as i64) as i32);
    let ok = states.len() == 4
        && states[0] == (capped, true)
        && states[1] == (capped, true)
        && states[2] == ((240, 60), false)
        && states[3] == ((240, 60), false)
        && allocated.len() == 4
        && allocated[0] == capped
        && allocated[1] == capped;
    r.check(
        "a real image wider than the column is capped at the column, missing and remote ones are placeholders",
        ok && column < w,
        || format!("column {column}, states {states:?}, allocated {allocated:?}"),
    );
    // Narrow column: the cap follows it.
    ed.view()
        .set_line_width(crate::editor::view::LineWidth::Narrow);
    pump(400);
    settle(ed, r);
    let column = ed.view().width() - 2 * ed.view().column_margin();
    let states = ed.image_states();
    r.check(
        "the cap follows the column when the line width changes",
        states.first().is_some_and(|s| s.0.0 == column && s.1),
        || format!("column {column}, states {states:?}"),
    );
    ed.view()
        .set_line_width(crate::editor::view::LineWidth::Medium);
    ed.set_image_resolver(Box::new(|_| None));
    let _ = std::fs::remove_file(&path);
    // Let the column go back before the next check loads its note.
    pump(600);
    settle(ed, r);
}

/// ED-11: an image that failed to decode is decoded again once the vault's
/// files change (the window calls `links_changed` on a catalog change), so
/// a fixed file shows without reopening the note.
pub(super) fn image_follows_file(ed: &LiveEditor, r: &mut Report) {
    use crate::editor::images::{self, Located};
    use gtk::{gdk, glib};
    let dir = std::env::temp_dir().join(format!("burrow-fidelity-refresh-{}", std::process::id()));
    let path = dir.join("a.png");
    if std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&path, b"not a png"))
        .is_err()
    {
        r.check("a test image can be written", false, || {
            format!("{} isn't writable", path.display())
        });
        return;
    }
    let file = path.clone();
    ed.set_image_resolver(Box::new(move |_| Some(Located::File(file.clone()))));
    // The hint tells a decode in progress (hinted size) from a failed one
    // (the placeholder).
    ed.load("# T\n\n![[a.png|100x50]]\n\ntext\n");
    let failed = wait_for(3000, || ed.image_states() == [(images::PLACEHOLDER, false)]);
    let (w, h) = (40, 30);
    let pixels = glib::Bytes::from_owned(vec![0x80u8; (w * h * 4) as usize]);
    let texture =
        gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &pixels, (w * 4) as usize);
    let written = texture.save_to_png(&path).is_ok();
    // A catalog change (another file arrived in the vault) reaches the
    // editor as this call; the harness has no vault to watch.
    ed.links_changed();
    let decoded = wait_for(3000, || ed.image_states().first().is_some_and(|s| s.1));
    settle(ed, r);
    let fits = ed.image_fits();
    r.check(
        "an image that failed to decode shows once its file is fixed and the vault changes",
        failed && written && decoded && fits == [true],
        || {
            format!(
                "failed first {failed}, fixed file written {written}, states {:?}, fits {fits:?}",
                ed.image_states()
            )
        },
    );
    ed.set_image_resolver(Box::new(|_| None));
    let _ = std::fs::remove_dir_all(&dir);
    pump(200);
}
