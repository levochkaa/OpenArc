//! The pending sheet belongs to one window. Its answer covers only the rows it asked about.

#[derive(Default)]
pub(super) struct DownloadClose {
    pending: Option<Vec<u32>>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Decision {
    Wait,
    Ask,
    /// Cancel these running rows before releasing any pages.
    Close(Vec<u32>),
}

impl DownloadClose {
    pub(super) fn request(&mut self, last: bool, running: impl Iterator<Item = u32>, approved: &[u32]) -> Decision {
        if self.pending.is_some() {
            return Decision::Wait;
        }
        if !last {
            return Decision::Close(Vec::new());
        }
        let ids: Vec<_> = running.collect();
        if ids.iter().all(|id| approved.contains(id)) {
            return Decision::Close(ids);
        }
        self.pending = Some(ids);
        Decision::Ask
    }

    pub(super) fn answer(&mut self, accepted: bool) -> Option<Vec<u32>> {
        self.pending.take().filter(|_| accepted)
    }
}

#[cfg(test)]
mod tests {
    use super::{Decision::*, DownloadClose};

    #[test]
    fn only_the_last_incognito_window_with_running_downloads_asks() {
        let mut close = DownloadClose::default();
        assert_eq!(close.request(false, [7].into_iter(), &[]), Close(vec![]));
        assert_eq!(close.request(true, [].into_iter(), &[]), Close(vec![]));
        assert_eq!(close.request(true, [7].into_iter(), &[]), Ask);
        let approved = close.answer(true).unwrap();
        assert_eq!(close.request(false, [7].into_iter(), &approved), Close(vec![]));
    }

    #[test]
    fn a_second_close_waits_even_if_the_transfer_finishes_and_escape_allows_a_retry() {
        let mut close = DownloadClose::default();
        assert_eq!(close.request(true, [7].into_iter(), &[]), Ask);
        assert_eq!(close.request(true, [].into_iter(), &[]), Wait);
        assert_eq!(close.answer(false), None);
        assert_eq!(close.answer(true), None);
        assert_eq!(close.request(true, [7].into_iter(), &[]), Ask);
    }

    #[test]
    fn new_downloads_need_consent_and_finished_ones_are_left_alone() {
        let mut close = DownloadClose::default();
        assert_eq!(close.request(true, [7].into_iter(), &[]), Ask);
        let approved = close.answer(true).unwrap();
        assert_eq!(close.request(true, [7, 9].into_iter(), &approved), Ask);
        let approved = close.answer(true).unwrap();
        assert_eq!(close.request(true, [9].into_iter(), &approved), Close(vec![9]));
    }
}
