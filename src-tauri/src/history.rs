//! The open song plus its undo and redo history.

use crate::project::{Command, Project};

/// How many steps back Undo can go.
const MAX_UNDO: usize = 200;

pub struct Doc {
    project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    last_gesture: Option<u64>,
    /// Goes up on every change; lets autosave tell whether there is anything new to write.
    revision: u64,
}

impl Doc {
    pub fn new(project: Project) -> Self {
        Doc { project, undo: Vec::new(), redo: Vec::new(), last_gesture: None, revision: 0 }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Applies a command and records it for undo.
    ///
    /// Commands that share a `gesture` id and arrive back to back (one slider
    /// drag, one paint stroke) become a single undo step. Commands that change
    /// nothing leave the history alone.
    pub fn apply(&mut self, command: Command, gesture: Option<u64>) -> Result<(), String> {
        let before = self.project.clone();
        self.project.apply(command)?;
        if self.project == before {
            return Ok(());
        }
        let same_gesture = gesture.is_some() && gesture == self.last_gesture;
        if !same_gesture {
            self.undo.push(before);
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_gesture = gesture;
        self.revision += 1;
        Ok(())
    }

    /// Applies several commands as one undo step. If any of them fails,
    /// none are kept and the error says which one (counting from 1).
    pub fn apply_batch(&mut self, commands: Vec<Command>) -> Result<(), String> {
        let before = self.project.clone();
        for (index, command) in commands.into_iter().enumerate() {
            if let Err(e) = self.project.apply(command) {
                self.project = before;
                return Err(format!("Command {} failed, so nothing was changed: {e}", index + 1));
            }
        }
        if self.project != before {
            self.remember(before);
        }
        Ok(())
    }

    /// Swaps in a different song but keeps the old one in the undo history.
    pub fn replace_undoable(&mut self, project: Project) {
        if project != self.project {
            let before = std::mem::replace(&mut self.project, project);
            self.remember(before);
        }
    }

    fn remember(&mut self, before: Project) {
        self.undo.push(before);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.last_gesture = None;
        self.revision += 1;
    }

    /// Stores a plugin's own settings with its track, without creating an
    /// undo step. Returns whether anything changed.
    pub fn set_plugin_state(&mut self, track: u32, effect: bool, state: String) -> bool {
        let changed = self.project.set_plugin_state(track, effect, state);
        if changed {
            self.revision += 1;
        }
        changed
    }

    /// Steps back once. Returns false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.project, previous));
        self.last_gesture = None;
        self.revision += 1;
        true
    }

    /// Steps forward once. Returns false when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.project, next));
        self.last_gesture = None;
        self.revision += 1;
        true
    }

    /// Swaps in a different song (New or Open) and forgets the history.
    pub fn replace(&mut self, project: Project) {
        self.project = project;
        self.undo.clear();
        self.redo.clear();
        self.last_gesture = None;
        self.revision += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bpm(value: f32) -> Command {
        Command::SetBpm { bpm: value }
    }

    #[test]
    fn undo_and_redo_walk_through_changes() {
        let mut doc = Doc::new(Project::starter());
        assert!(!doc.undo(), "nothing to undo at first");
        doc.apply(bpm(100.0), None).unwrap();
        doc.apply(bpm(90.0), None).unwrap();

        assert!(doc.undo());
        assert_eq!(doc.project().bpm, 100.0);
        assert!(doc.undo());
        assert_eq!(doc.project().bpm, 120.0);
        assert!(!doc.undo());

        assert!(doc.redo());
        assert!(doc.redo());
        assert_eq!(doc.project().bpm, 90.0);
        assert!(!doc.redo());
    }

    #[test]
    fn one_gesture_is_one_undo_step() {
        let mut doc = Doc::new(Project::starter());
        for value in [121.0, 125.0, 133.0] {
            doc.apply(bpm(value), Some(7)).unwrap(); // one slider drag
        }
        doc.apply(bpm(140.0), Some(8)).unwrap(); // a second drag
        assert!(doc.undo());
        assert_eq!(doc.project().bpm, 133.0);
        assert!(doc.undo());
        assert_eq!(doc.project().bpm, 120.0);
    }

    #[test]
    fn an_undo_between_two_commands_splits_the_gesture() {
        let mut doc = Doc::new(Project::starter());
        doc.apply(bpm(100.0), Some(1)).unwrap();
        doc.undo();
        doc.apply(bpm(110.0), Some(1)).unwrap();
        assert!(doc.undo());
        assert_eq!(doc.project().bpm, 120.0);
    }

    #[test]
    fn a_batch_is_one_undo_step_and_all_or_nothing() {
        let mut doc = Doc::new(Project::starter());
        let start = doc.project().clone();
        doc.apply_batch(vec![bpm(100.0), Command::AddSynth, Command::ClearSong]).unwrap();
        assert_eq!(doc.project().bpm, 100.0);
        assert!(doc.undo());
        assert_eq!(*doc.project(), start);
        assert!(!doc.undo());

        let error = doc.apply_batch(vec![bpm(90.0), bpm(f32::NAN), bpm(80.0)]).unwrap_err();
        assert!(error.starts_with("Command 2 failed"), "{error}");
        assert_eq!(*doc.project(), start);
        assert!(!doc.undo());
    }

    #[test]
    fn an_undoable_replace_can_be_taken_back() {
        let mut doc = Doc::new(Project::starter());
        doc.replace_undoable(Project::blank());
        assert_eq!(*doc.project(), Project::blank());
        assert!(doc.undo());
        assert_eq!(*doc.project(), Project::starter());
    }

    #[test]
    fn a_new_change_clears_redo() {
        let mut doc = Doc::new(Project::starter());
        doc.apply(bpm(100.0), None).unwrap();
        doc.undo();
        doc.apply(bpm(80.0), None).unwrap();
        assert!(!doc.redo());
    }

    #[test]
    fn failed_and_no_op_commands_leave_history_alone() {
        let mut doc = Doc::new(Project::starter());
        let revision = doc.revision();
        assert!(doc.apply(bpm(f32::NAN), None).is_err());
        doc.apply(bpm(120.0), None).unwrap(); // already 120
        assert_eq!(doc.revision(), revision);
        assert!(!doc.undo());
    }

    #[test]
    fn replacing_the_song_forgets_history() {
        let mut doc = Doc::new(Project::starter());
        doc.apply(bpm(100.0), None).unwrap();
        doc.replace(Project::blank());
        assert!(!doc.undo());
        assert!(!doc.redo());
        assert_eq!(*doc.project(), Project::blank());
    }

    #[test]
    fn history_is_capped() {
        let mut doc = Doc::new(Project::starter());
        for i in 0..MAX_UNDO + 50 {
            doc.apply(bpm(41.0 + (i % 100) as f32 + (i / 100) as f32 * 0.5), None).unwrap();
        }
        let mut steps = 0;
        while doc.undo() {
            steps += 1;
        }
        assert_eq!(steps, MAX_UNDO);
    }
}
