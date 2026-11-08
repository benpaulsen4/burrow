//! THROWAWAY: minimal repro of iter_location on lines with invisible text.
use relm4::gtk::{self, prelude::*};

pub fn run(view: &gtk::TextView) {
    let buf = view.buffer();
    buf.set_text("ab**cd**ef\nplain line here");
    let hidden = gtk::TextTag::builder().invisible(true).build();
    buf.tag_table().add(&hidden);
    let mut a = buf.iter_at_offset(2);
    let mut b = buf.iter_at_offset(4);
    buf.apply_tag(&hidden, &a, &b);
    a = buf.iter_at_offset(6);
    b = buf.iter_at_offset(8);
    buf.apply_tag(&hidden, &a, &b);
    let ctx = glib_ctx();
    while ctx.pending() { ctx.iteration(false); }
    for off in 0..=10 {
        let it = buf.iter_at_offset(off);
        let r = view.iter_location(&it);
        println!("probe offset {off} char {:?} -> x={} w={}", it.char(), r.x(), r.width());
    }
}

fn glib_ctx() -> gtk::glib::MainContext {
    gtk::glib::MainContext::default()
}
