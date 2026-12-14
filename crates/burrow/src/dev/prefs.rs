//! Fidelity checks for Preferences (spec §12, boards F1, F2): the dialog's
//! rows write their settings, each Editor setting reaches an open editor at
//! once (§20: nothing needs a restart), and the Vault page's settings are
//! written to `.burrow/settings.json` and read back.
//!
//! The dialog runs on in-memory GSettings and a vault in a temporary folder:
//! nothing reaches the user's dconf or notes.

use super::harness::{Report, pump};
use crate::app::preferences::{Preferences, PrefsInit, PrefsMsg};
use crate::app::vault::{GioEffects, Vault};
use crate::editor::LiveEditor;
use crate::editor::prefs::{self, EditorFont};
use crate::editor::view::column_margin;
use burrow_core::markdown::Pos;
use burrow_core::vault::state::{self, NewNotesIn};
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk::{self, pango};
use relm4::prelude::*;
use std::path::Path;
use std::rc::Rc;

/// The height of the first line that starts with `start`, if there is one.
fn line_height(ed: &LiveEditor, start: &str) -> Option<i32> {
    let b = ed.buffer();
    (0..b.line_count()).find_map(|l| {
        let a = b.iter_at_line(l)?;
        let mut e = a;
        e.forward_to_line_end();
        b.text(&a, &e, true)
            .starts_with(start)
            .then(|| ed.view().line_yrange(&ed.view().iter_at(Pos::new(l, 0))).1)
    })
}

/// The view's body font size in points.
fn body_points(ed: &LiveEditor) -> f64 {
    ed.view()
        .pango_context()
        .font_description()
        .map(|d| d.size() as f64 / pango::SCALE as f64)
        .unwrap_or(0.0)
}

/// The dialog's rows the checks drive.
struct Rows {
    use_system_font: adw::SwitchRow,
    font_row: adw::ActionRow,
    font_label: gtk::Label,
    line_width: adw::ComboRow,
    spell_check: adw::SwitchRow,
    show_syntax: adw::SwitchRow,
    location: adw::ActionRow,
    new_notes: adw::ComboRow,
    attachment_folder: adw::ActionRow,
    attachment_label: gtk::Label,
    obsidian_types: adw::SwitchRow,
}

impl Rows {
    fn of(ctl: &Controller<Preferences>) -> Self {
        let w = ctl.widgets();
        Rows {
            use_system_font: w.use_system_font.clone(),
            font_row: w.font_row.clone(),
            font_label: w.font_label.clone(),
            line_width: w.line_width.clone(),
            spell_check: w.spell_check.clone(),
            show_syntax: w.show_syntax.clone(),
            location: w.location.clone(),
            new_notes: w.new_notes.clone(),
            attachment_folder: w.attachment_folder.clone(),
            attachment_label: w.attachment_label.clone(),
            obsidian_types: w.obsidian_types.clone(),
        }
    }
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    let settings = crate::settings::in_memory();
    let font = EditorFont::install(&settings);
    ed.follow_preferences(&settings);
    let dir = std::env::temp_dir().join(format!("burrow-prefs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Media")).ok();
    std::fs::create_dir_all(dir.join(".git")).ok();
    let vault = match Vault::open(dir.clone(), settings.clone(), Rc::new(GioEffects)) {
        Ok(v) => v,
        Err(e) => {
            r.check("Preferences opens on a vault", false, || e.to_string());
            return;
        }
    };
    let ctl = Preferences::builder()
        .launch(PrefsInit {
            settings: settings.clone(),
            vault: vault.clone(),
        })
        .detach();
    ctl.widget().present(Some(ed.view()));
    pump(300);
    editor_page(ed, &ctl, &settings, r);
    vault_page(&ctl, &vault, &dir, r);
    ctl.widget().force_close();
    drop(ctl);
    obsidian_folder_wins(ed, &settings, &dir, r);
    // Back to the defaults the other checks expect.
    settings.reset("line-width");
    pump(300);
    drop(font);
    pump(300);
    let _ = std::fs::remove_dir_all(&dir);
}

fn editor_page(
    ed: &LiveEditor,
    ctl: &Controller<Preferences>,
    settings: &gtk::gio::Settings,
    r: &mut Report,
) {
    // Clones, so no borrow of the widgets is held while the component
    // updates them.
    let w = Rows::of(ctl);
    let mapped = w.use_system_font.is_mapped();
    r.check(
        "Preferences opens on its Editor page (F1)",
        mapped && ctl.widget().visible_page().is_some(),
        || format!("Use System Font mapped {mapped}"),
    );
    // Line Width (ED-09): each choice reaches the open editor's column.
    let mut seen = Vec::new();
    let mut ok = true;
    for (i, lw) in prefs::LINE_WIDTHS.into_iter().enumerate() {
        w.line_width.set_selected(i as u32);
        pump(250);
        let key = settings.string("line-width").to_string();
        let width = ed.view().width();
        let margin = ed.view().column_margin();
        ok &= key == prefs::line_width_nick(lw) && margin == column_margin(width, lw);
        seen.push(format!(
            "{lw:?}: key {key}, margin {margin} at width {width}"
        ));
    }
    r.check(
        "Line Width in Preferences changes an open editor's column at once (ED-09)",
        ok,
        || seen.join("; "),
    );
    settings.set_string("line-width", "wide").ok();
    pump(100);
    r.check(
        "the Line Width row follows its setting",
        w.line_width.selected() == 2,
        || format!("selected {}", w.line_width.selected()),
    );
    w.line_width.set_selected(1);
    pump(250);

    // The font (THEME-03): insensitive while Use System Font is on, then the
    // chosen family and size are the body's, and headings scale from it.
    let sensitive_before = w.font_row.is_sensitive();
    // r1's sample lines; another fixture may have neither.
    let body_before = line_height(ed, "Some ");
    let h1_before = line_height(ed, "# Heading 1");
    let pts_before = body_points(ed);
    w.use_system_font.set_active(false);
    pump(100);
    let sensitive_after = w.font_row.is_sensitive();
    r.check(
        "Editor Font is insensitive while Use System Font is on (F1)",
        !sensitive_before && sensitive_after && !settings.boolean("use-system-font"),
        || format!("sensitive {sensitive_before} then {sensitive_after}"),
    );
    // What the font chooser hands back.
    ctl.sender()
        .send(PrefsMsg::FontChosen(pango::FontDescription::from_string(
            "Serif 18",
        )))
        .ok();
    pump(600);
    let stored = settings.string("editor-font").to_string();
    let shown = w.font_label.label().to_string();
    let family = ed
        .view()
        .pango_context()
        .font_description()
        .and_then(|d| d.family().map(|f| f.to_string()));
    let pts = body_points(ed);
    let body = line_height(ed, "Some ");
    let h1 = line_height(ed, "# Heading 1");
    r.check(
        "a chosen Editor Font is the open editor's body font at once (§12)",
        stored == "Serif 18"
            && shown == "Serif 18"
            && family.as_deref() == Some("Serif")
            && pts / pts_before == 1.5,
        || {
            format!(
                "stored {stored:?}, row {shown:?}, family {family:?}, {pts} pt (was {pts_before})"
            )
        },
    );
    let scaled = "the body and headings scale from the chosen size (THEME-03)";
    match (body_before, body, h1_before, h1) {
        (Some(body_before), Some(body), Some(h1_before), Some(h1)) => {
            r.check(scaled, body > body_before && h1 > h1_before, || {
                format!("body {body_before} → {body}, H1 {h1_before} → {h1}")
            })
        }
        _ => r.skip(
            scaled,
            "no “Some …” body line or “# Heading 1” in this note",
        ),
    }
    // What the font change restyled and placed is what a full restyle
    // gives: the pill gaps, code's tab stops and table heights were
    // measured in the old font.
    let (styles, spots) = (ed.style_snapshot(), ed.overlay_spots());
    ed.restyle_all();
    pump(300);
    let (styles_again, again) = (ed.style_snapshot(), ed.overlay_spots());
    let differ = styles
        .iter()
        .zip(&styles_again)
        .filter(|(a, b)| a != b)
        .count();
    r.check(
        "a font change restyles the note: tags and overlays are a full restyle's",
        differ == 0 && styles.len() == styles_again.len() && spots == again,
        || format!("{differ} characters styled differently; overlays {spots:?} then {again:?}"),
    );
    w.use_system_font.set_active(true);
    pump(600);
    let pts = body_points(ed);
    let body_back = line_height(ed, "Some ");
    r.check(
        "Use System Font goes back to the system font at 12 pt (THEME-03)",
        pts == pts_before && body_back == body_before && !w.font_row.is_sensitive(),
        || format!("{pts} pt, body line {body_back:?} (was {body_before:?})"),
    );

    // Spell Check (ED-22): off stops checking an open editor and hides its
    // menu; on brings both back.
    let other = LiveEditor::new(std::path::PathBuf::new());
    other.enable_spell_check(settings);
    let state = |e: &LiveEditor| {
        let on = e.spell_adapter().is_some_and(|a| a.is_enabled());
        (on, e.view().extra_menu().is_some())
    };
    let before = state(&other);
    w.spell_check.set_active(false);
    pump(100);
    let off = state(&other);
    w.spell_check.set_active(true);
    pump(100);
    let on = state(&other);
    r.check(
        "Spell Check off stops checking open editors and hides the menu (ED-22)",
        before == (true, true) && off == (false, false) && on == (true, true),
        || format!("before {before:?}, off {off:?}, on {on:?}"),
    );

    // Show Markdown Syntax is what new windows start with;
    // a window reads it only when it opens (`window/mod.rs`).
    w.show_syntax.set_active(true);
    pump(100);
    r.check(
        "Show Markdown Syntax in Preferences saves what new windows start with",
        settings.boolean("show-markdown-syntax"),
        || format!("key {}", settings.boolean("show-markdown-syntax")),
    );
    w.show_syntax.set_active(false);
}

fn vault_page(ctl: &Controller<Preferences>, vault: &Vault, dir: &Path, r: &mut Report) {
    let w = Rows::of(ctl);
    let shown = w.location.title().to_string();
    r.check(
        "the Vault page shows the vault's folder (F2)",
        shown.ends_with(&*dir.file_name().unwrap_or_default().to_string_lossy()),
        || format!("{shown:?}"),
    );
    let saved = || state::load_settings(dir);
    w.new_notes.set_selected(1);
    pump(100);
    r.check(
        "Create New Notes In is saved and in force at once (§12)",
        vault.settings().new_notes_in == NewNotesIn::VaultRoot
            && saved().new_notes_in == NewNotesIn::VaultRoot,
        || format!("vault {:?}, file {:?}", vault.settings(), saved()),
    );
    w.obsidian_types.set_active(false);
    pump(100);
    r.check(
        "Use Obsidian Property Types is saved and in force at once (PROP-03)",
        !vault.settings().use_obsidian_property_types && !saved().use_obsidian_property_types,
        || format!("vault {:?}, file {:?}", vault.settings(), saved()),
    );
    let send = |p: &Path| {
        ctl.sender()
            .send(PrefsMsg::AttachmentFolderChosen(p.to_path_buf()))
            .ok();
        pump(100);
    };
    send(&dir.join("Media"));
    let label = w.attachment_label.label().to_string();
    r.check(
        "a chosen Attachment Folder is saved vault-relative and shown (ED-18)",
        vault.settings().attachment_folder == "Media"
            && saved().attachment_folder == "Media"
            && label == "Media",
        || {
            format!(
                "vault {:?}, file {:?}, row {label:?}",
                vault.settings(),
                saved()
            )
        },
    );
    send(Path::new("/"));
    send(&dir.join(".git"));
    // Read back trimmed, it would name another folder.
    std::fs::create_dir_all(dir.join(" img")).ok();
    send(&dir.join(" img"));
    r.check(
        "a folder outside the vault, hidden, or named with outer spaces is refused, and nothing changes",
        vault.settings().attachment_folder == "Media" && saved().attachment_folder == "Media",
        || format!("vault {:?}, file {:?}", vault.settings(), saved()),
    );
    let reopened = Vault::open(
        dir.to_path_buf(),
        crate::settings::in_memory(),
        Rc::new(GioEffects),
    )
    .map(|v| v.settings())
    .ok();
    r.check(
        "the vault settings round-trip through .burrow/settings.json",
        reopened.as_ref() == Some(&vault.settings()),
        || format!("reopened {reopened:?}, in force {:?}", vault.settings()),
    );
}

/// ED-18: with Obsidian's attachment folder set, the row shows that one and
/// can't be changed.
fn obsidian_folder_wins(
    ed: &LiveEditor,
    settings: &gtk::gio::Settings,
    dir: &Path,
    r: &mut Report,
) {
    std::fs::create_dir_all(dir.join(".obsidian")).ok();
    // Obsidian's folder, and its empty setting: the vault's own folder.
    for (json, shows) in [
        (r#"{"attachmentFolderPath": "Files/img"}"#, "Files/img"),
        (r#"{"attachmentFolderPath": ""}"#, "/"),
    ] {
        std::fs::write(dir.join(".obsidian/app.json"), json).ok();
        let Ok(vault) = Vault::open(dir.to_path_buf(), settings.clone(), Rc::new(GioEffects))
        else {
            r.check("Preferences opens on an Obsidian vault", false, || {
                "can't open".into()
            });
            return;
        };
        let ctl = Preferences::builder()
            .launch(PrefsInit {
                settings: settings.clone(),
                vault,
            })
            .detach();
        ctl.widget().present(Some(ed.view()));
        pump(200);
        let w = Rows::of(&ctl);
        let label = w.attachment_label.label().to_string();
        r.check(
            &format!(
                "Obsidian's attachment folder shows ({shows}), and the row can't change it (ED-18)"
            ),
            label == shows && !w.attachment_folder.is_sensitive(),
            || {
                format!(
                    "row {label:?}, sensitive {}",
                    w.attachment_folder.is_sensitive()
                )
            },
        );
        ctl.widget().force_close();
        pump(100);
    }
}
