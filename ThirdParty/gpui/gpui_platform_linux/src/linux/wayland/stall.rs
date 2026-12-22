// An advisory signal for offscreen clients. This never takes ownership of a
// frame wakeup or changes GPUI visibility. Watch only real outstanding commits.
use gpui::{ForegroundExecutor, Subscription};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(1);
const GRACE: Duration = Duration::from_millis(100);

/// Becomes true once the compositor has answered `wl_display.sync`.
pub(super) type Reply = Arc<AtomicBool>;

#[derive(Default)]
pub(super) struct Stall {
    observers: RefCell<Vec<Rc<dyn Fn(bool)>>>,
    since: Cell<Option<Instant>>,
    armed: Cell<bool>,
    suspended: Cell<bool>,
    stalled: Cell<bool>,
    sync: OnceCell<Box<dyn Fn() -> Reply>>,
}

impl Stall {
    pub(super) fn observe(
        self: &Rc<Self>,
        callback: Box<dyn Fn(bool)>,
    ) -> (bool, Subscription) {
        let callback: Rc<dyn Fn(bool)> = callback.into();
        let listener = Rc::downgrade(&callback);
        self.observers.borrow_mut().push(callback);
        let weak = Rc::downgrade(self);
        let subscription = Subscription::new(move || {
            if let (Some(stall), Some(callback)) = (weak.upgrade(), listener.upgrade()) {
                let mut observers = stall.observers.borrow_mut();
                observers.retain(|item| !Rc::ptr_eq(item, &callback));
                if observers.is_empty() {
                    stall.since.set(None);
                    stall.stalled.set(stall.suspended.get());
                }
            }
        });
        (self.stalled.get(), subscription)
    }

    /// How to ask whether the compositor still reads our requests.
    pub(super) fn set_sync(&self, sync: Box<dyn Fn() -> Reply>) {
        self.sync.set(sync).ok();
    }

    fn ask(&self) -> Reply {
        self.sync
            .get()
            .map_or_else(|| Arc::new(AtomicBool::new(true)), |sync| sync())
    }

    fn publish(&self, value: bool) {
        if self.stalled.replace(value) == value {
            return;
        }
        // Observers may cancel themselves or their neighbours from a callback.
        let callbacks: Vec<_> = self.observers.borrow().iter().map(Rc::downgrade).collect();
        for callback in callbacks {
            if self.stalled.get() != value {
                break;
            }
            if let Some(callback) = callback.upgrade() {
                callback(value);
            }
        }
    }

    pub(super) fn suspend(&self, suspended: bool) {
        self.suspended.set(suspended);
        self.since.set(None);
        self.publish(suspended);
    }

    pub(super) fn done(&self) {
        self.since.set(None);
        self.publish(self.suspended.get());
    }

    pub(super) fn resume_on_input(&self) -> bool {
        if self.suspended.get() || !self.stalled.get() {
            return false;
        }
        self.since.set(None);
        self.publish(false);
        true
    }

    pub(super) fn close(&self) {
        self.since.set(None);
        self.observers.take();
    }

    // Keep one timer across many vblanks. No timeout when idle, unobserved,
    // explicitly suspended or already stalled. A genuine done still wakes us.
    pub(super) fn committed(self: &Rc<Self>, executor: &ForegroundExecutor) {
        if self.stalled.get() || self.since.get().is_some() || self.observers.borrow().is_empty() {
            return;
        }
        self.since.set(Some(Instant::now()));
        if self.armed.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        let background = executor.background_executor();
        executor
            .spawn(async move {
                let mut delay = LIMIT;
                let mut check = None;
                loop {
                    background.timer(delay).await;
                    let Some(stall) = weak.upgrade() else { return };
                    if let Some(since) = stall.since.get() {
                        let wait = wait_again(since, Instant::now(), &mut check, || stall.ask());
                        if let Some(wait) = wait {
                            delay = wait;
                            continue;
                        }
                        stall.armed.set(false);
                        stall.publish(true);
                    } else {
                        stall.armed.set(false);
                    }
                    break;
                }
            })
            .detach();
    }
}

struct Check {
    since: Instant,
    reply: Reply,
    answered: Option<Instant>,
}

// A frozen compositor answers nothing at all, while one that merely skips our
// surface still answers a sync. Only the latter is a stall: count GRACE from
// the reply, so a callback sent after a freeze can still arrive. Do not take a
// late UI turn as confirmation either.
fn wait_again(
    since: Instant,
    now: Instant,
    check: &mut Option<Check>,
    ask: impl FnOnce() -> Reply,
) -> Option<Duration> {
    let age = now.saturating_duration_since(since);
    if age < LIMIT {
        *check = None;
        return Some(LIMIT - age);
    }
    match check.as_mut().filter(|check| check.since == since) {
        None => {
            *check = Some(Check {
                since,
                reply: ask(),
                answered: None,
            });
        }
        Some(check) if check.reply.load(Relaxed) => {
            if check
                .answered
                .is_some_and(|at| (GRACE..=GRACE * 2).contains(&now.saturating_duration_since(at)))
            {
                return None;
            }
            check.answered = Some(now);
        }
        Some(_) => {}
    }
    Some(GRACE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_wait_surviving_two_timely_turns_can_stall() {
        let t = Instant::now();
        let mut check = None;
        let mut turn = |since, now| wait_again(since, now, &mut check, || Arc::new(true.into()));
        assert_eq!(turn(t, t + LIMIT), Some(GRACE));
        assert_eq!(turn(t, t + LIMIT + GRACE), Some(GRACE));
        assert_eq!(turn(t, t + LIMIT + GRACE * 2), None);
        let next = t + LIMIT;
        assert_eq!(turn(next, next + GRACE), Some(LIMIT - GRACE));
        assert_eq!(turn(next, next + LIMIT), Some(GRACE));
        assert_eq!(turn(next, next + LIMIT + GRACE), Some(GRACE));
        let late = next + LIMIT * 3;
        assert_eq!(turn(next, late), Some(GRACE));
        assert_eq!(turn(next, late + GRACE), None);
    }

    #[test]
    fn a_frozen_compositor_is_not_a_stall_until_it_answers() {
        let t = Instant::now();
        let mut check = None;
        let reply = Reply::default();
        let mut turn = |since, now| wait_again(since, now, &mut check, || reply.clone());
        for step in 0..50 {
            assert_eq!(turn(t, t + LIMIT + GRACE * step), Some(GRACE));
        }
        // It woke up: the pending callback gets a whole GRACE after the reply.
        reply.store(true, Relaxed);
        let woke = t + LIMIT + GRACE * 50;
        assert_eq!(turn(t, woke), Some(GRACE));
        assert_eq!(turn(woke, woke + GRACE), Some(LIMIT - GRACE));
        assert_eq!(turn(t, woke + GRACE * 2), Some(GRACE));
    }

    #[test]
    fn closing_during_delivery_skips_the_remaining_live_subscriptions() {
        let stall = Rc::new(Stall::default());
        let weak = Rc::downgrade(&stall);
        let (_, _first) = stall.observe(Box::new(move |_| weak.upgrade().unwrap().close()));
        let (_, _second) = stall.observe(Box::new(|_| panic!("window already closed")));
        stall.suspend(true);
        assert!(stall.observers.borrow().is_empty());
    }

    #[test]
    fn a_reentrant_resume_cancels_delivery_of_the_old_stall() {
        let stall = Rc::new(Stall::default());
        let weak = Rc::downgrade(&stall);
        let (_, _first) = stall.observe(Box::new(move |value| {
            if value {
                weak.upgrade().unwrap().done();
            }
        }));
        let (_, _second) = stall.observe(Box::new(|value| assert!(!value)));
        stall.publish(true);
        assert!(!stall.stalled.get());
    }

    #[test]
    fn suspended_wins_over_done_and_cancelling_a_neighbour_is_safe() {
        let stall = Rc::new(Stall::default());
        let other = Rc::new(RefCell::new(None::<Subscription>));
        let events = Rc::new(RefCell::new(Vec::new()));
        let (snapshot, _first) = stall.observe(Box::new({
            let other = other.clone();
            let events = events.clone();
            move |value| {
                other.borrow_mut().take();
                events.borrow_mut().push(value);
            }
        }));
        assert!(!snapshot);
        *other.borrow_mut() = Some(stall.observe(Box::new(|_| panic!("cancelled"))).1);
        stall.suspend(true);
        stall.done();
        assert!(!stall.resume_on_input());
        assert!(stall.observe(Box::new(|_| {})).0);
        stall.suspend(false);
        stall.publish(true);
        assert!(stall.resume_on_input());
        stall.publish(true);
        stall.done();
        stall.done();
        assert_eq!(*events.borrow(), [true, false, true, false, true, false]);
    }
}
