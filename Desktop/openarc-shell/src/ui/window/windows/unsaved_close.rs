//! A closure that would lose a session that is not stored asks first (the Mac app's `BrowserSessionClosureGuard`).
//! The question belongs to one window, and Close Without Saving covers only the closure it answered.

#[derive(Default)]
pub(in crate::ui::window) struct UnsavedClose {
    asking: bool,
    discard: bool,
}

#[derive(Debug, PartialEq)]
pub(in crate::ui::window) enum Decision {
    /// The question shows: another close or Quit waits for its answer.
    Wait,
    Ask,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui::window) enum Answer {
    Cancel,
    /// Save again, and ask again when that fails too.
    Retry,
    Discard,
}

impl UnsavedClose {
    /// `stored`: every session this closure ends was saved a moment ago.
    pub(in crate::ui::window) fn request(&mut self, stored: bool) -> Decision {
        if self.asking {
            return Decision::Wait;
        }
        if std::mem::take(&mut self.discard) || stored {
            return Decision::Close;
        }
        self.asking = true;
        Decision::Ask
    }

    /// Whether the closure is tried again.
    pub(in crate::ui::window) fn answer(&mut self, answer: Answer) -> bool {
        if !std::mem::take(&mut self.asking) {
            return false;
        }
        self.discard = answer == Answer::Discard;
        answer != Answer::Cancel
    }

    /// The answer of a question with Cancel, Retry and Close Without Saving, in that order; a dismissed one cancels.
    pub(in crate::ui::window) fn answer_at(index: Option<usize>) -> Answer {
        match index {
            Some(1) => Answer::Retry,
            Some(2) => Answer::Discard,
            _ => Answer::Cancel,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, Decision::*, UnsavedClose};

    #[test]
    fn a_stored_session_closes_without_a_question() {
        let mut close = UnsavedClose::default();
        assert_eq!(close.request(true), Close);
        assert_eq!(close.request(true), Close);
    }

    #[test]
    fn retry_saves_again_and_asks_again_while_it_fails() {
        let mut close = UnsavedClose::default();
        assert_eq!(close.request(false), Ask);
        assert_eq!(close.request(false), Wait, "a second close waits for the answer");
        assert_eq!(close.request(true), Wait, "even when a save took meanwhile");
        assert!(close.answer(Answer::Retry));
        assert_eq!(close.request(false), Ask);
        assert!(close.answer(Answer::Retry));
        assert_eq!(close.request(true), Close);
    }

    #[test]
    fn cancel_keeps_the_window_and_the_next_close_asks_again() {
        let mut close = UnsavedClose::default();
        assert_eq!(close.request(false), Ask);
        assert!(!close.answer(Answer::Cancel));
        assert_eq!(close.request(false), Ask);
    }

    #[test]
    fn close_without_saving_covers_one_closure_only() {
        let mut close = UnsavedClose::default();
        assert_eq!(close.request(false), Ask);
        assert!(close.answer(Answer::Discard));
        assert_eq!(close.request(false), Close);
        assert_eq!(close.request(false), Ask, "a later close of a session that still cannot be saved asks again");
    }

    #[test]
    fn an_answer_nobody_asked_for_changes_nothing() {
        let mut close = UnsavedClose::default();
        assert!(!close.answer(Answer::Discard));
        assert_eq!(close.request(false), Ask);
        assert_eq!(UnsavedClose::answer_at(None), Answer::Cancel);
        assert_eq!(UnsavedClose::answer_at(Some(0)), Answer::Cancel);
        assert_eq!(UnsavedClose::answer_at(Some(1)), Answer::Retry);
        assert_eq!(UnsavedClose::answer_at(Some(2)), Answer::Discard);
    }
}
