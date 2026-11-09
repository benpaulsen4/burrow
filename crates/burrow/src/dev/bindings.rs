//! `burrow --bindings FILE`: list the key bindings GtkTextView and
//! GtkSourceView install on the editor view, for the §14 binding audit.
//! They live in the shortcut controllers GTK attaches to the widget.

use crate::editor::LiveEditor;
use relm4::gtk::{self, prelude::*};

pub fn run(ed: &LiveEditor) {
    let controllers = ed.view().observe_controllers();
    let mut lines = Vec::new();
    for i in 0..controllers.n_items() {
        let Some(c) = controllers
            .item(i)
            .and_downcast::<gtk::ShortcutController>()
        else {
            continue;
        };
        for j in 0..c.n_items() {
            let Some(s) = c.item(j).and_downcast::<gtk::Shortcut>() else {
                continue;
            };
            let trigger = s
                .trigger()
                .map(|t| t.to_str().to_string())
                .unwrap_or_default();
            let action = s
                .action()
                .map(|a| a.to_str().to_string())
                .unwrap_or_default();
            let args = s
                .arguments()
                .map(|v| v.print(false).to_string())
                .unwrap_or_default();
            lines.push(format!("binding {trigger}\t{action} {args}"));
        }
    }
    lines.sort();
    lines.dedup();
    for l in lines {
        println!("{l}");
    }
}
