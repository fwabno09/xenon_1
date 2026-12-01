//! Undo and redo: the steps kept, and moving through them.

use super::changes::transaction_result_json;
use super::Engine;
use crate::error::XnError;
use xenon_opc::changeset::ChangeSet;

/// What [`Engine::restore_look`] needs: the document as it was before a
/// theme was put on it, and what has been done to it since. A theme reads
/// many colours into few, so it cannot be worked out backwards.
///
/// Cloned into every [`Step`] taken while a theme is on, so the bytes are
/// shared rather than copied: they never change once taken.
#[derive(Debug, Clone)]
pub(super) struct BeforeTheme {
    pub(super) bytes: std::sync::Arc<[u8]>,
    pub(super) log: ChangeSet,
    pub(super) since: Vec<Vec<crate::transaction::TxnOp>>,
}

/// One version of the document `undo` or `redo` can go back to: all the
/// state a transaction can change, as it was. The bytes and the log are a
/// matched pair -- the log is what explains those bytes to the loss check
/// -- so they are only ever restored together.
#[derive(Debug)]
pub(super) struct Step {
    pub(super) bytes: Vec<u8>,
    pub(super) log: ChangeSet,
    before_theme: Option<BeforeTheme>,
}

/// The most steps kept back. The oldest is let go past this.
const MAX_UNDO_STEPS: usize = 100;

/// The most document bytes kept back across all steps: past this the
/// oldest steps are let go, down to one. A 7.5 MB deck keeps about 70.
const MAX_UNDO_BYTES: usize = 512 * 1024 * 1024;

/// Whole-document snapshots, one per transaction (or per run of
/// transactions sharing an `undo_group`).
///
/// **Why snapshots and not inverse ops.** Every op would need an exact
/// inverse, and several cannot have one cheaper than the document itself
/// (a theme reads many colours into few; a delete takes a shape's
/// relationships with it). A snapshot is the one undo that is right for
/// every op there is now and every op added later, at the price of memory,
/// which [`MAX_UNDO_BYTES`] bounds.
///
/// **Only transactions are recorded.** The typed mutation methods
/// (`set_run_text` and the rest, called directly) are not steps: an undo
/// after one goes back past it, to the version before the last
/// transaction.
#[derive(Debug, Default)]
pub(super) struct History {
    pub(super) back: std::collections::VecDeque<Step>,
    pub(super) forward: Vec<Step>,
    /// Bytes held by `back`.
    held: usize,
    /// The `undo_group` of the last transaction, while the next one could
    /// still join its step. Cleared by `undo` and `redo`.
    pub(super) open_group: Option<String>,
}

impl History {
    pub(super) fn push_back(&mut self, step: Step) {
        self.held += step.bytes.len();
        self.back.push_back(step);
        while self.back.len() > MAX_UNDO_STEPS
            || (self.held > MAX_UNDO_BYTES && self.back.len() > 1)
        {
            if let Some(gone) = self.back.pop_front() {
                self.held -= gone.bytes.len();
            }
        }
    }

    fn pop_back(&mut self) -> Option<Step> {
        let step = self.back.pop_back()?;
        self.held -= step.bytes.len();
        Some(step)
    }
}

impl Engine {
    /// Whether `undo` has a step to take back.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.history.back.is_empty()
    }

    /// Whether `redo` has a step to take again.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.history.forward.is_empty()
    }

    /// Whether the document is, byte for byte, the one that was opened.
    #[must_use]
    pub fn is_as_opened(&self) -> bool {
        self.current == self.opened
    }

    /// Everything a transaction can change, as it is now.
    pub(super) fn snapshot(&self) -> Step {
        Step {
            bytes: self.current.clone(),
            log: self.changeset.clone(),
            before_theme: self.before_theme.clone(),
        }
    }

    /// `undo` (`back`) or `redo`: swap the document for the step's, and
    /// keep where it was on the other stack.
    pub(super) fn step_history(
        &mut self,
        back: bool,
        ops: &[crate::transaction::TxnOp],
    ) -> Result<String, XnError> {
        let name = if back { "undo" } else { "redo" };
        let taken = if back {
            self.history.pop_back()
        } else {
            self.history.forward.pop()
        };
        let Some(step) = taken else {
            return Err(crate::transaction::rejected(
                0,
                name,
                None,
                &format!("there is nothing to {name}"),
            ));
        };
        let here = self.snapshot();
        if back {
            self.history.forward.push(here);
        } else {
            self.history.push_back(here);
        }
        self.restore(step.bytes, step.log);
        self.before_theme = step.before_theme;
        self.history.open_group = None;
        // Any part may differ, slides added or taken away among them.
        let mut parts = self.ordered_slide_part_names();
        parts.push("/ppt/presentation.xml".to_string());
        Ok(transaction_result_json(ops, &[None], parts))
    }
}
