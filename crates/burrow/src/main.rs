//! Burrow: a native GNOME notes app for plain Markdown vaults.
//!
//! Milestone 1 only proves the GTK stack builds; the real window arrives in
//! milestone 2 (editor) and 3 (vault and sidebar).

use relm4::adw::prelude::*;
use relm4::prelude::*;
use relm4::adw;

pub const APP_ID: &str = "tech.benpaulsen.Burrow";

struct App;

#[relm4::component]
impl SimpleComponent for App {
    type Init = ();
    type Input = ();
    type Output = ();

    view! {
        adw::ApplicationWindow {
            set_title: Some("Burrow"),
            set_default_size: (900, 700),

            adw::ToolbarView {
                add_top_bar = &adw::HeaderBar {},
                #[wrap(Some)]
                set_content = &adw::StatusPage {
                    set_title: "Burrow",
                    set_description: Some("Nothing to see yet."),
                },
            },
        }
    }

    fn init(_: (), root: Self::Root, _sender: ComponentSender<Self>) -> ComponentParts<Self> {
        let model = App;
        let widgets = view_output!();
        ComponentParts { model, widgets }
    }
}

fn main() {
    // Keep GTK from parsing our arguments; later milestones take a vault path.
    RelmApp::new(APP_ID).with_args(Vec::new()).run::<App>(());
}
