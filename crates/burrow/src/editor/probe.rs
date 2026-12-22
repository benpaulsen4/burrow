//! Harness-only probes on `LiveEditor`. Compiled with the `dev` feature only; the
//! fidelity and benchmark harness in `crate::dev` drives the editor through these.

use super::*;

impl LiveEditor {
    pub fn base_dir(&self) -> PathBuf {
        self.inner.base_dir.borrow().clone()
    }

    /// The search matches drawn now (the fidelity checks).
    pub fn matches(&self) -> Vec<Range> {
        self.inner.view.matches()
    }

    /// How long the last `load` took, in µs (PERF-03).
    pub fn load_us(&self) -> u128 {
        self.inner.state.borrow().load_us
    }

    /// PROP-06: whether the warning after the opening line of front matter
    /// that isn't valid shows (fidelity checks).
    pub fn front_warning_shown(&self) -> bool {
        self.inner.front_warning.is_visible()
    }

    /// How long the most recent re-parse and restyle took (PERF-01 split).
    pub fn last_timing(&self) -> Timing {
        self.inner.state.borrow().timing
    }

    /// Re-parse and restyle now, as the idle handler would.
    pub fn reparse_now(&self) -> Timing {
        self.inner.reparse_now()
    }

    /// Hold back reveal changes while a mouse button is down (ED-04). The
    /// editor calls this itself from its pointer events; tests call it too.
    pub fn set_pointer_down(&self, down: bool) {
        self.inner.set_pointer_down(down);
    }

    pub fn task_count(&self) -> usize {
        self.with_model(|m| {
            m.widgets
                .iter()
                .filter(|w| matches!(w, burrow_core::markdown::Widget::Task { .. }))
                .count()
        })
    }

    /// Click the `n`th task's checkbox the way a pointer would: hit-test
    /// its overlay's centre, then act on what was hit (§6.1 G5). Returns
    /// false if no overlay was found there.
    pub fn click_nth_task(&self, n: usize) -> bool {
        let Some(wi) = self.inner.nth_task(n) else {
            return false;
        };
        // Overlays exist only near the screen: bring the task there first.
        // §6.1 G10: scroll_to_mark waits for line heights to be known
        // (scroll_to_iter doesn't, and lands short on a long note).
        let line = self.with_model(|m| overlays::anchor_line(&m.widgets[wi]));
        self.inner.view.scroll_to_pos(Pos::new(line, 0), 0.5);
        let ctx = glib::MainContext::default();
        for _ in 0..10 {
            while ctx.pending() {
                ctx.iteration(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.inner.position_overlays();
        let Some((x, y)) = self.inner.overlay_centre(wi) else {
            return false;
        };
        match self.inner.overlay_at(x, y) {
            Some(hit) if hit == wi => {
                self.inner.activate_widget(hit);
                true
            }
            _ => false,
        }
    }

    /// Position the overlays now; returns how long it took, in µs (PERF-02).
    pub fn position_now(&self) -> u128 {
        self.position_pass().0
    }

    /// One positioning pass: how long it took in µs, and how many overlays
    /// it moved or newly placed.
    pub fn position_pass(&self) -> (u128, usize) {
        let before = self.inner.moved.get();
        let t = Instant::now();
        self.inner.position_overlays();
        (t.elapsed().as_micros(), self.inner.moved.get() - before)
    }

    /// Forget every overlay's position, so the next pass moves them all.
    pub fn invalidate_positions(&self) {
        self.inner.invalidate_positions();
    }

    /// Run any restyling still queued for idle time to completion, and
    /// return how long each idle chunk took, in µs (PERF-01).
    pub fn drain_restyle(&self) -> Vec<u128> {
        let chunks = std::iter::from_fn(|| self.inner.restyle_chunk()).collect();
        self.drain_highlights();
        chunks
    }

    /// Highlight every queued code block now (ED-20; for checks). Returns
    /// each block's time in µs.
    pub fn drain_highlights(&self) -> Vec<u128> {
        std::iter::from_fn(|| self.inner.highlight_one()).collect()
    }

    /// Run one idle restyle chunk now; its time in µs, or None if nothing
    /// was queued (PERF-01; for fidelity checks).
    pub fn one_chunk(&self) -> Option<u128> {
        self.inner.restyle_chunk()
    }

    /// The code token category tagged at `p` (ED-20).
    pub fn token_at(&self, p: Pos) -> Option<highlight::Cat> {
        let it = self.inner.iter(p);
        highlight::CATS
            .into_iter()
            .find(|c| it.has_tag(self.inner.tags.token(*c)))
    }

    /// Every overlay showing now, with the model widget it's
    /// placed for (None: showing but not placed) and its position.
    pub fn overlay_spots(&self) -> Vec<overlays::OverlaySpot> {
        self.inner.overlay_spots()
    }

    /// Restyle the whole note from scratch, synchronously.
    pub fn restyle_all(&self) {
        self.inner.state.borrow_mut().full_restyle = true;
        self.inner.reparse_now();
        self.drain_restyle();
    }

    /// One value per character: which editor tags cover it, and the height
    /// any space tag on it reserves. For checking that incremental
    /// restyling matches a full one.
    pub fn style_snapshot(&self) -> Vec<u64> {
        let tags = self.inner.tags.all();
        // ED-22: misspellings are libspelling's, found asynchronously, not
        // the restyle's.
        let spelling = self.spell_adapter().and_then(|a| a.tag());
        let b = &self.inner.buffer;
        let mut out = Vec::with_capacity(b.char_count() as usize);
        let mut it = b.start_iter();
        while !it.is_end() {
            // A hash of the tag indices and space heights, so the number of
            // tags is unlimited (FNV-1a).
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            let mut mix = |v: u64| h = (h ^ v).wrapping_mul(0x0100_0000_01b3);
            let on = it.tags();
            for (i, t) in tags.iter().enumerate() {
                if on.contains(t) {
                    mix(i as u64);
                }
            }
            for t in &on {
                if !tags.contains(t)
                    && !self.inner.tags.token_tags().contains(t)
                    && spelling.as_ref() != Some(t)
                {
                    mix(1 << 32 | t.pixels_above_lines() as u64);
                    mix(2 << 32 | t.pixels_below_lines() as u64);
                }
            }
            out.push(h);
            it.forward_char();
        }
        out
    }

    /// Restyling (a re-parse or idle chunks) or overlay positioning is
    /// still queued.
    pub fn work_pending(&self) -> bool {
        self.restyle_pending()
            || self.inner.position_pending.get()
            || self.inner.chunks_pending.get()
            || self.inner.highlight_idle.get()
            || self.inner.highlight_wait.is_pending()
    }

    /// A re-parse or restyle is still queued (PERF-01).
    pub fn restyle_pending(&self) -> bool {
        let st = self.inner.state.borrow();
        st.scheduled || !st.queue.is_empty()
    }

    /// How many visible lines have tags that disagree with the model:
    /// body tag missing, a style missing, or a marker not hidden when it
    /// should be. 0 means the first screen is styled (PERF-03).
    pub fn visible_style_mismatches(&self) -> usize {
        let (first, last) = self.inner.first_screen();
        self.inner.style_mismatches(first, last)
    }

    /// `visible_style_mismatches` over the whole note (a check, not the bench).
    pub fn style_mismatches_all(&self) -> usize {
        self.inner
            .style_mismatches(0, self.inner.buffer.line_count() - 1)
    }

    /// Remove every pill room and indent tag, as a check's way of breaking
    /// the styling. Returns how many characters had one.
    pub fn strip_pill_tags(&self) -> usize {
        let b = &self.inner.buffer;
        let mut n = 0;
        let mut it = b.start_iter();
        while !it.is_end() {
            n += self.inner.tags.pill_tags().any(|t| it.has_tag(t)) as usize;
            it.forward_char();
        }
        for t in self.inner.tags.pill_tags() {
            b.remove_tag(t, &b.start_iter(), &b.end_iter());
        }
        n
    }

    /// Each image widget's displayed size, and whether its picture (rather
    /// than a placeholder) shows, in model order.
    pub fn image_states(&self) -> Vec<((i32, i32), bool)> {
        self.inner.image_states()
    }

    /// For the bench: the image slots' placeholder icons.
    pub fn image_slot_icons(&self) -> Vec<gtk::Image> {
        self.inner.image_slot_icons()
    }

    /// Each image frame's allocated size.
    pub fn image_allocations(&self) -> Vec<(i32, i32)> {
        self.inner.image_allocations()
    }

    /// Does each image frame sit inside its line's space?
    pub fn image_fits(&self) -> Vec<bool> {
        self.inner.image_fits()
    }

    /// How many overlays are showing.
    pub fn visible_overlays(&self) -> usize {
        self.inner.visible_overlays()
    }

    /// The model widget a click at (x, y) would hit.
    pub fn overlay_hit(&self, x: f64, y: f64) -> Option<usize> {
        self.inner.overlay_at(x, y)
    }

    /// What Ctrl+Enter does (ED-23). Returns false when the
    /// cursor's line has no task.
    pub fn ctrl_enter(&self) -> bool {
        self.inner.toggle_task_at_cursor()
    }

    /// The spell check adapter, once checking is set up.
    pub fn spell_adapter(&self) -> Option<libspelling::TextBufferAdapter> {
        self.inner.spell.borrow().as_ref().map(|s| s.adapter())
    }

    /// Spell check the whole note again, as a language change does (ED-22).
    pub fn spell_recheck(&self) {
        if let Some(s) = self.inner.spell.borrow().as_ref() {
            s.recheck();
        }
    }

    /// Turn spell checking on or off, as the `spell-check` setting does
    /// (ED-22).
    pub fn spell_set_enabled(&self, on: bool) {
        if let Some(s) = self.inner.spell.borrow().as_ref() {
            s.set_enabled(on);
        }
    }

    /// What a right-click at (x, y) in the view's widget
    /// coordinates does before the menu opens (ED-22).
    pub fn spell_right_click(&self, x: f64, y: f64) {
        self.inner.spell_at_point(x, y);
    }

    /// A pointer press at (x, y) in the view's widget
    /// coordinates, as the editor's click handler sees it (§6.1 G5).
    /// Returns true if it hit an overlay or a callout's icon (ED-15).
    pub fn click_at(&self, x: f64, y: f64) -> bool {
        self.inner.click_overlay(x, y) || self.inner.click_callout_icon(x, y, 1)
    }

    /// What the editor's capture-phase key controller does with
    /// a key (after the link popup's). True: the key was taken.
    pub fn key_press(&self, key: gtk::gdk::Key, mods: gtk::gdk::ModifierType) -> bool {
        self.inner.editor_key(key, 0, mods)
    }

    /// The centre of the `n`th task's checkbox, if it's showing.
    pub fn task_centre(&self, n: usize) -> Option<(f64, f64)> {
        self.inner.overlay_centre(self.inner.nth_task(n)?)
    }

    /// Toggle the `n`th task directly, with no hit-test.
    pub fn toggle_nth_task(&self, n: usize) {
        if let Some(wi) = self.inner.nth_task(n) {
            self.inner.toggle_task(wi);
        }
    }

    /// Where the `n`th task's `[ ]` symbol is.
    pub fn nth_task_symbol(&self, n: usize) -> Option<Pos> {
        let wi = self.inner.nth_task(n)?;
        match self.inner.state.borrow().model.widgets.get(wi) {
            Some(burrow_core::markdown::Widget::Task { symbol, .. }) => Some(*symbol),
            _ => None,
        }
    }

    /// Scroll so the `n`th task is at the top of the view.
    pub fn scroll_to_nth_task(&self, n: usize) {
        if let Some(p) = self.nth_task_symbol(n) {
            self.inner.view.scroll_to_pos(p, 0.0);
        }
    }

    /// Which elements are active (one flag per model element).
    pub fn active(&self) -> Vec<bool> {
        self.inner.state.borrow().active.clone()
    }

    /// How many characters on `line` carry a hiding tag or an
    /// inline style.
    pub fn hidden_or_styled_chars(&self, line: i32) -> usize {
        let mut it = self.inner.view.iter_at(Pos::new(line, 0));
        let mut n = 0;
        while it.line() == line && !it.ends_line() {
            if it
                .tags()
                .iter()
                .any(|t| self.inner.tags.is_hiding_or_inline(t))
            {
                n += 1;
            }
            it.forward_char();
        }
        n
    }

    /// (ED-08, §6.1 G14) Every block's box (code, quote or
    /// callout) as (first line, last line, top y, bottom y), as it's drawn.
    pub fn block_boxes(&self) -> Vec<(i32, i32, i32, i32)> {
        use burrow_core::markdown::Deco;
        let st = self.inner.state.borrow();
        st.model
            .decos
            .iter()
            .filter_map(|d| match d {
                Deco::Block { first, last, .. } => {
                    let (top, bottom) = self.inner.view.block_span(*first, *last);
                    Some((*first, *last, top, bottom))
                }
                _ => None,
            })
            .collect()
    }

    /// Where `line`'s text really is, as (top y, bottom y): its
    /// layout line less the space tags applied to it. Measured from the
    /// tags, not the model, so it shows what GTK lays out.
    pub fn text_extent(&self, line: i32) -> (i32, i32) {
        let it = self.inner.view.iter_at(Pos::new(line, 0));
        let (y, h) = self.inner.view.line_yrange(&it);
        let (mut above, mut below) = (0, 0);
        for t in it.tags() {
            above = above.max(t.pixels_above_lines());
            below = below.max(t.pixels_below_lines());
        }
        (y + above, y + h - below)
    }

    /// (§6.1 G11) Lines where a character carrying the `hidden`
    /// tag shares its line with a tag that has `pixels-below-lines`, which
    /// makes GTK's layout crash on that line.
    pub fn g11_violations(&self) -> Vec<i32> {
        let b = &self.inner.buffer;
        let hidden = &self.inner.tags.hidden;
        (0..b.line_count())
            .filter(|&line| {
                let mut it = self.inner.view.iter_at(Pos::new(line, 0));
                let (mut below, mut has_hidden) = (false, false);
                while it.line() == line && !it.is_end() {
                    for t in it.tags() {
                        below |= t.pixels_below_lines() > 0;
                        has_hidden |= &t == hidden;
                    }
                    if !it.forward_char() {
                        break;
                    }
                }
                below && has_hidden
            })
            .collect()
    }

    /// Read the current model.
    pub fn with_model<R>(&self, f: impl FnOnce(&Model) -> R) -> R {
        f(&self.inner.state.borrow().model)
    }
}
