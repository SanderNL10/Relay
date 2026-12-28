//! Undo for the macro editor.

use crate::data::types::{MacroDoc, MacroStep};
use std::time::{Duration, Instant};

const MAX_ENTRIES: usize = 50;
/// Changes this close together, like typing a number, count as one edit.
const MERGE_WINDOW: Duration = Duration::from_millis(800);

type Snapshot = (String, Vec<MacroStep>);

/// Watches the open macro and remembers how it looked before each edit.
#[derive(Default)]
pub struct UndoHistory {
    current: Option<Snapshot>,
    past: Vec<Snapshot>,
    last_edit: Option<Instant>,
}

impl UndoHistory {
    /// Call after every possible edit; does nothing when the steps are unchanged.
    pub fn observe(&mut self, doc: &MacroDoc, now: Instant) {
        let Some((name, steps)) = &mut self.current else {
            self.current = Some((doc.name.clone(), doc.steps.clone()));
            return;
        };
        if *steps == doc.steps {
            if *name != doc.name {
                name.clone_from(&doc.name);
                // Saved under a new name: undo must not bring back the old one, or Update would
                // overwrite the wrong saved macro.
                self.past.iter_mut().for_each(|(old, _)| old.clone_from(&doc.name));
            }
            return;
        }
        // Adding or removing steps is always its own edit, however fast it happens.
        let merge = steps.len() == doc.steps.len()
            && self.last_edit.is_some_and(|t| now.duration_since(t) < MERGE_WINDOW);
        let before = self.current.replace((doc.name.clone(), doc.steps.clone()));
        if !merge {
            self.past.extend(before);
            if self.past.len() > MAX_ENTRIES {
                self.past.remove(0);
            }
        }
        self.last_edit = Some(now);
    }

    /// Forgets everything, because a different macro was opened.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The next edit gets its own entry instead of merging with the last one.
    pub fn seal(&mut self) {
        self.last_edit = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    /// Puts back the macro as it was before the last edit.
    pub fn undo(&mut self, doc: &mut MacroDoc) -> bool {
        let Some((name, steps)) = self.past.pop() else {
            return false;
        };
        self.current = Some((name.clone(), steps.clone()));
        self.last_edit = None;
        doc.name = name;
        doc.steps = steps;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(ms: u32) -> MacroStep {
        MacroStep { step_type: 0, delay_ms: ms, ..Default::default() }
    }

    #[test]
    fn undo_keeps_the_name_of_a_macro_saved_as_a_copy() {
        let t = Instant::now();
        let mut h = UndoHistory::default();
        let mut doc = MacroDoc { name: "farm".into(), steps: vec![wait(1)], ..Default::default() };
        h.observe(&doc, t);
        doc.steps.push(wait(2));
        h.observe(&doc, t);
        doc.name = "farm2".into();
        h.observe(&doc, t);
        assert!(h.undo(&mut doc));
        assert_eq!((doc.name.as_str(), doc.steps.len()), ("farm2", 1));
    }

    #[test]
    fn undoes_deletes_and_clears_and_merges_typing() {
        let t = Instant::now();
        let mut h = UndoHistory::default();
        let mut doc = MacroDoc { name: "farm".into(), steps: vec![wait(1), wait(2)], ..Default::default() };
        h.observe(&doc, t);
        assert!(!h.can_undo());

        doc.steps.remove(0);
        h.observe(&doc, t);
        h.observe(&doc, t);
        doc.steps.clear();
        doc.name = "Untitled".into();
        h.observe(&doc, t);

        assert!(h.undo(&mut doc));
        assert_eq!((doc.name.as_str(), doc.steps.clone()), ("farm", vec![wait(2)]));
        h.observe(&doc, t);
        assert!(h.undo(&mut doc));
        assert_eq!(doc.steps, [wait(1), wait(2)]);
        assert!(!h.undo(&mut doc));

        // Typing 1, 15, 150 into one field is a single edit.
        for (i, ms) in [10, 15, 150].into_iter().enumerate() {
            doc.steps[0].delay_ms = ms;
            h.observe(&doc, t + Duration::from_secs(5) + Duration::from_millis(100 * i as u64));
        }
        assert!(h.undo(&mut doc));
        assert_eq!(doc.steps[0].delay_ms, 1);

        doc.steps.clear();
        h.observe(&doc, t);
        h.reset();
        assert!(!h.can_undo());
    }
}
