//! Widgets floated over the text: task checkboxes (and, from Tasks 15 and
//! 16, images and tables).
//!
//! - GTK can't remove a text view's overlay children (§6.1 G4), so each
//!   kind of widget comes from a pool and is reused; spare ones are hidden.
//! - Overlay children never get clicks (§6.1 G5). A capture-phase click
//!   gesture on the view hit-tests them and acts for them, so they're
//!   display widgets only.
//! - Only overlays on visible lines are positioned, and only when something
//!   may have moved them (PERF-02).

use super::Inner;
use super::tags::TASK_INDENT;
use burrow_core::markdown::Widget;
use relm4::gtk::{self, graphene, prelude::*};

/// Lines beyond the visible ones that are positioned too, so widgets are
/// already in place when they scroll in.
const POSITION_SLACK: i32 = 40;

pub(super) struct TaskSlot {
    button: gtk::CheckButton,
    /// Last position given to `move_overlay`, to skip no-op moves.
    at: Option<(i32, i32)>,
    /// Positioned for its current binding. Only a placed slot is shown or
    /// hit-tested: an unplaced one sits at (0, 0) or at its old task's spot.
    placed: bool,
}

/// The pools, and which slot each model widget is bound to.
#[derive(Default)]
pub(super) struct Pools {
    tasks: Vec<TaskSlot>,
    /// One entry per `model.widgets` entry.
    bound: Vec<Option<Slot>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Task(usize),
}

impl Inner {
    /// Bind every model widget to a pooled overlay, after a re-parse.
    pub(super) fn rebind_overlays(&self) {
        let widgets = self.state.borrow().model.widgets.clone();
        let mut pools = std::mem::take(&mut *self.overlays.borrow_mut());
        pools.bound.clear();
        let mut tasks = 0;
        for w in &widgets {
            let slot = match w {
                Widget::Task { checked, .. } => {
                    if tasks == pools.tasks.len() {
                        let button = gtk::CheckButton::new();
                        button.set_can_focus(false);
                        button.add_css_class("md-task");
                        self.view.add_overlay(&button, 0, 0);
                        pools.tasks.push(TaskSlot {
                            button,
                            at: None,
                            placed: false,
                        });
                    }
                    pools.tasks[tasks].placed = false;
                    pools.tasks[tasks].button.set_active(*checked);
                    tasks += 1;
                    Some(Slot::Task(tasks - 1))
                }
                _ => None,
            };
            pools.bound.push(slot);
        }
        for spare in &mut pools.tasks[tasks..] {
            spare.placed = false;
            spare.button.set_visible(false);
        }
        *self.overlays.borrow_mut() = pools;
        for wi in 0..widgets.len() {
            self.sync_widget(wi);
        }
        // Place the ones in range now, so they don't wait (hidden) for idle.
        self.position_overlays();
    }

    /// Show or hide widget `wi`'s overlay to match its element's state.
    pub(super) fn sync_widget(&self, wi: usize) {
        let st = self.state.borrow();
        let Some(w) = st.model.widgets.get(wi) else {
            return;
        };
        let pools = self.overlays.borrow();
        let el = w.element();
        match pools.bound.get(wi).copied().flatten() {
            Some(Slot::Task(k)) => {
                // ED-03: the checkbox becomes the raw `[ ]` while active.
                // ED-06: in raw mode it shows beside the raw marker.
                let active = st.active.get(el).copied().unwrap_or(false);
                pools.tasks[k]
                    .button
                    .set_visible(pools.tasks[k].placed && (st.raw || !active));
            }
            None => {}
        }
    }

    /// Re-sync the overlays of the widgets belonging to these elements.
    pub(super) fn sync_widgets_of(&self, elements: &[usize]) {
        let wis: Vec<usize> = {
            let st = self.state.borrow();
            st.model
                .widgets
                .iter()
                .enumerate()
                .filter(|(_, w)| elements.contains(&w.element()))
                .map(|(i, _)| i)
                .collect()
        };
        for wi in wis {
            self.sync_widget(wi);
        }
    }

    /// Move the overlays on (and near) the visible lines into place.
    pub(super) fn position_overlays(&self) {
        if self.view.width() <= 0 {
            return;
        }
        let (top, bottom) = self.view.visible_lines();
        let (top, bottom) = (top - POSITION_SLACK, bottom + POSITION_SLACK);
        let st = self.state.borrow();
        let mut pools = self.overlays.borrow_mut();
        for (wi, w) in st.model.widgets.iter().enumerate() {
            let Some(slot) = pools.bound.get(wi).copied().flatten() else {
                continue;
            };
            if let (Widget::Task { line, element, .. }, Slot::Task(k)) = (w, slot) {
                let active = st.active.get(*element).copied().unwrap_or(false);
                let slot = &mut pools.tasks[k];
                // Out of range, or showing its raw marker instead: not
                // placed, so not shown and not hit-testable. It's placed
                // again by the pass that follows the change.
                if *line < top || *line > bottom || !(st.raw || !active) {
                    slot.placed = false;
                    slot.button.set_visible(false);
                    continue;
                }
                slot.button.set_visible(true);
                let start = st.model.elements[*element].range.start;
                let rect = self.view.pos_rect(&self.view.iter_at(start));
                let (_, h, _, _) = slot.button.measure(gtk::Orientation::Vertical, -1);
                let (_, bw, _, _) = slot.button.measure(gtk::Orientation::Horizontal, -1);
                let x = rect.x() - TASK_INDENT + (TASK_INDENT - bw) / 2 - 4;
                let y = rect.y() + (rect.height() - h) / 2;
                if slot.at != Some((x, y)) {
                    self.view.move_overlay(&slot.button, x, y);
                    slot.at = Some((x, y));
                }
                slot.placed = true;
            }
        }
    }

    /// The model widget whose visible overlay covers (x, y), in the view's
    /// widget coordinates (§6.1 G5).
    pub(super) fn overlay_at(&self, x: f64, y: f64) -> Option<usize> {
        let pools = self.overlays.borrow();
        let point = graphene::Point::new(x as f32, y as f32);
        pools.bound.iter().position(|slot| {
            let w: gtk::Widget = match slot {
                Some(Slot::Task(k)) => pools.tasks[*k].button.clone().upcast(),
                None => return false,
            };
            let placed = matches!(slot, Some(Slot::Task(k)) if pools.tasks[*k].placed);
            placed
                && w.is_visible()
                && w.compute_bounds(&self.view)
                    .is_some_and(|b| b.contains_point(&point))
        })
    }

    /// What a click on widget `wi` does.
    pub(super) fn activate_widget(&self, wi: usize) {
        let is_task = matches!(
            self.state.borrow().model.widgets.get(wi),
            Some(Widget::Task { .. })
        );
        if is_task {
            self.toggle_task(wi);
        }
    }

    /// ED-19: toggle `[ ]`/`[x]` in the source: exactly one character, as
    /// one undo step.
    pub(super) fn toggle_task(&self, wi: usize) {
        let (symbol, checked) = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task {
                symbol, checked, ..
            }) => (*symbol, *checked),
            _ => return,
        };
        let mut a = self.iter(symbol);
        let mut b = a;
        b.forward_char();
        // The replace would push a caret sitting right before the symbol
        // past the new character: put the selection back where it was.
        let (insert, bound) = (
            self.buffer.iter_at_mark(&self.buffer.get_insert()).offset(),
            self.buffer
                .iter_at_mark(&self.buffer.selection_bound())
                .offset(),
        );
        self.buffer.begin_user_action();
        self.buffer.delete(&mut a, &mut b);
        self.buffer.insert(&mut a, if checked { " " } else { "x" });
        let at = |o: i32| self.buffer.iter_at_offset(o);
        if (
            self.buffer.iter_at_mark(&self.buffer.get_insert()).offset(),
            self.buffer
                .iter_at_mark(&self.buffer.selection_bound())
                .offset(),
        ) != (insert, bound)
        {
            self.buffer.select_range(&at(insert), &at(bound));
        }
        self.buffer.end_user_action();
    }

    /// ED-23: Ctrl+Enter toggles the task on the cursor's line. Returns
    /// false when the line has no task.
    pub(super) fn toggle_task_at_cursor(&self) -> bool {
        let line = {
            let b = &self.buffer;
            b.iter_at_mark(&b.get_insert()).line()
        };
        let wi = self
            .state
            .borrow()
            .model
            .widgets
            .iter()
            .position(|w| matches!(w, Widget::Task { line: l, .. } if *l == line));
        match wi {
            Some(wi) => {
                self.toggle_task(wi);
                true
            }
            None => false,
        }
    }

    /// For tests: the model widget index of the `n`th task.
    pub(super) fn nth_task(&self, n: usize) -> Option<usize> {
        self.state
            .borrow()
            .model
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| matches!(w, Widget::Task { .. }))
            .nth(n)
            .map(|(i, _)| i)
    }

    /// For tests: how many overlays are showing.
    pub(super) fn visible_overlays(&self) -> usize {
        let pools = self.overlays.borrow();
        pools.tasks.iter().filter(|t| t.button.is_visible()).count()
    }

    /// For tests: the centre of widget `wi`'s overlay, if it's showing.
    pub(super) fn overlay_centre(&self, wi: usize) -> Option<(f64, f64)> {
        let pools = self.overlays.borrow();
        let w: gtk::Widget = match pools.bound.get(wi).copied().flatten()? {
            Slot::Task(k) => pools.tasks[k].button.clone().upcast(),
        };
        if !w.is_visible() {
            return None;
        }
        let b = w.compute_bounds(&self.view)?;
        Some((
            (b.x() + b.width() / 2.0) as f64,
            (b.y() + b.height() / 2.0) as f64,
        ))
    }
}
