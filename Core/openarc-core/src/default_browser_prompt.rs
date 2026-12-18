//! After a skipped welcome, offer a week as the default browser. Ask once at the end of the week.
//! Both interfaces persist each question as done before showing it, even if the app quits during the dialog.
//!
//! Apart from those questions, OpenArc remembers being the default browser ([`hold_check`]): when another browser
//! takes the links, it tells the person and offers to take them back, once more a day later, and never after an
//! answer until it is the default again.

/// A day: the first question comes no sooner after the welcome.
pub const RETRY_DELAY: f64 = 24. * 60. * 60.;
/// A week: the trial's length before the second question.
pub const TRIAL_LENGTH: f64 = 7. * 24. * 60. * 60.;

/// Where the asking stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreDefaultBrowserPromptStage {
    /// The welcome has not run.
    None,
    /// The welcome's step was passed over.
    Skipped,
    /// The person chose to try OpenArc as the default for a week.
    Trial,
    /// Nothing more to ask.
    Done,
}

/// The stage and when it began, in seconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreDefaultBrowserPromptState {
    pub stage: CoreDefaultBrowserPromptStage,
    pub since: f64,
}

/// A question to put to the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreDefaultBrowserAsk {
    /// "Try for a week" or "Not now".
    TryForAWeek,
    /// "Keep" or "Switch back".
    KeepAsDefault,
}

/// What a check leaves stored, and the question to ask now, if any.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreDefaultBrowserPromptCheck {
    pub state: CoreDefaultBrowserPromptState,
    pub ask: Option<CoreDefaultBrowserAsk>,
}

/// The stage's stored name.
#[uniffi::export(name = "core_default_browser_prompt_stage_name")]
pub fn stage_name(stage: CoreDefaultBrowserPromptStage) -> String {
    match stage {
        CoreDefaultBrowserPromptStage::None => "",
        CoreDefaultBrowserPromptStage::Skipped => "skipped",
        CoreDefaultBrowserPromptStage::Trial => "trial",
        CoreDefaultBrowserPromptStage::Done => "done",
    }
    .to_owned()
}

/// The stage a stored name names; none for anything else.
#[uniffi::export(name = "core_default_browser_prompt_stage_named")]
pub fn stage_named(name: Option<String>) -> CoreDefaultBrowserPromptStage {
    match name.as_deref().map(str::trim) {
        Some("skipped") => CoreDefaultBrowserPromptStage::Skipped,
        Some("trial") => CoreDefaultBrowserPromptStage::Trial,
        Some("done") => CoreDefaultBrowserPromptStage::Done,
        _ => CoreDefaultBrowserPromptStage::None,
    }
}

/// The state after the welcome closed at `now`: a person who did not make OpenArc the default is asked again later,
/// once. A state already past the start stays.
#[uniffi::export(name = "core_default_browser_prompt_after_welcome")]
pub fn after_welcome(
    state: CoreDefaultBrowserPromptState,
    is_default: bool,
    now: f64,
) -> CoreDefaultBrowserPromptState {
    if state.stage != CoreDefaultBrowserPromptStage::None {
        return state;
    }
    let stage = if is_default { CoreDefaultBrowserPromptStage::Done } else { CoreDefaultBrowserPromptStage::Skipped };
    CoreDefaultBrowserPromptState { stage, since: now }
}

/// Whether to ask now. A question asked is stored as answered before it shows, so a question closed without an
/// answer, or a quit, never brings it back. With the setting off (`enabled`) nothing is asked and the stage waits.
/// A person who made OpenArc the default themselves is not asked to try it; one who moved to another browser during
/// the trial is not asked to keep it.
#[uniffi::export(name = "core_default_browser_prompt_check")]
pub fn check(
    state: CoreDefaultBrowserPromptState,
    is_default: bool,
    enabled: bool,
    now: f64,
) -> CoreDefaultBrowserPromptCheck {
    let done = CoreDefaultBrowserPromptState { stage: CoreDefaultBrowserPromptStage::Done, since: now };
    let wait = CoreDefaultBrowserPromptCheck { state, ask: None };
    // A clock set back delays the question.
    let elapsed = (now - state.since).max(0.);
    match state.stage {
        CoreDefaultBrowserPromptStage::None | CoreDefaultBrowserPromptStage::Done => wait,
        _ if !enabled => wait,
        CoreDefaultBrowserPromptStage::Skipped if is_default => {
            CoreDefaultBrowserPromptCheck { state: done, ask: None }
        }
        CoreDefaultBrowserPromptStage::Skipped if elapsed >= RETRY_DELAY => {
            CoreDefaultBrowserPromptCheck { state: done, ask: Some(CoreDefaultBrowserAsk::TryForAWeek) }
        }
        CoreDefaultBrowserPromptStage::Trial if !is_default => CoreDefaultBrowserPromptCheck { state: done, ask: None },
        CoreDefaultBrowserPromptStage::Trial if elapsed >= TRIAL_LENGTH => {
            CoreDefaultBrowserPromptCheck { state: done, ask: Some(CoreDefaultBrowserAsk::KeepAsDefault) }
        }
        CoreDefaultBrowserPromptStage::Skipped | CoreDefaultBrowserPromptStage::Trial => wait,
    }
}

/// Whether a question may be due at `now`, before asking the system whether OpenArc is the default, which can be
/// slow: callers that check often skip [`check`] until this says so.
#[uniffi::export(name = "core_default_browser_prompt_due")]
pub fn due(state: CoreDefaultBrowserPromptState, enabled: bool, now: f64) -> bool {
    let elapsed = (now - state.since).max(0.);
    enabled
        && match state.stage {
            CoreDefaultBrowserPromptStage::Skipped => elapsed >= RETRY_DELAY,
            CoreDefaultBrowserPromptStage::Trial => elapsed >= TRIAL_LENGTH,
            CoreDefaultBrowserPromptStage::None | CoreDefaultBrowserPromptStage::Done => false,
        }
}

/// Only an explicit button press can change a system preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreDefaultBrowserChange {
    Unchanged,
    StartTrial,
    SwitchBack,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreDefaultBrowserPromptAnswer {
    pub state: CoreDefaultBrowserPromptState,
    pub change: CoreDefaultBrowserChange,
}

/// The first button tries or keeps OpenArc, the second declines or switches back. Closing has no effect.
#[uniffi::export(name = "core_default_browser_prompt_answered")]
pub fn answered(ask: CoreDefaultBrowserAsk, button: Option<u32>, now: f64) -> CoreDefaultBrowserPromptAnswer {
    use CoreDefaultBrowserChange::*;
    let change = match (ask, button) {
        (CoreDefaultBrowserAsk::TryForAWeek, Some(0)) => StartTrial,
        (CoreDefaultBrowserAsk::KeepAsDefault, Some(1)) => SwitchBack,
        _ => Unchanged,
    };
    let stage =
        if change == StartTrial { CoreDefaultBrowserPromptStage::Trial } else { CoreDefaultBrowserPromptStage::Done };
    CoreDefaultBrowserPromptAnswer { state: CoreDefaultBrowserPromptState { stage, since: now }, change }
}

/// A day: a notice of the lost default left unanswered comes once more, no sooner.
pub const LOSS_REMINDER_DELAY: f64 = 24. * 60. * 60.;

/// What OpenArc remembers of being the default browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreDefaultBrowserHoldStage {
    /// Never seen as the default.
    Unknown,
    /// The default at the last check.
    Held,
    /// Another browser took the links and the person was told once.
    Lost,
    /// Another browser has the links and there is nothing more to tell.
    Settled,
    /// The person asked OpenArc to hand the links back: the loss to come is their own choice.
    Leaving,
}

/// The stage and when it began, in seconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreDefaultBrowserHoldState {
    pub stage: CoreDefaultBrowserHoldStage,
    pub since: f64,
}

/// What a check leaves stored, and whether to tell the person now that OpenArc is no longer the default.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreDefaultBrowserHoldCheck {
    pub state: CoreDefaultBrowserHoldState,
    pub tell: bool,
}

/// The stage's stored name.
#[uniffi::export(name = "core_default_browser_hold_stage_name")]
pub fn hold_stage_name(stage: CoreDefaultBrowserHoldStage) -> String {
    match stage {
        CoreDefaultBrowserHoldStage::Unknown => "",
        CoreDefaultBrowserHoldStage::Held => "held",
        CoreDefaultBrowserHoldStage::Lost => "lost",
        CoreDefaultBrowserHoldStage::Settled => "settled",
        CoreDefaultBrowserHoldStage::Leaving => "leaving",
    }
    .to_owned()
}

/// The stage a stored name names; unknown for anything else.
#[uniffi::export(name = "core_default_browser_hold_stage_named")]
pub fn hold_stage_named(name: Option<String>) -> CoreDefaultBrowserHoldStage {
    match name.as_deref().map(str::trim) {
        Some("held") => CoreDefaultBrowserHoldStage::Held,
        Some("lost") => CoreDefaultBrowserHoldStage::Lost,
        Some("settled") => CoreDefaultBrowserHoldStage::Settled,
        Some("leaving") => CoreDefaultBrowserHoldStage::Leaving,
        _ => CoreDefaultBrowserHoldStage::Unknown,
    }
}

/// A check at `now`, whenever the app asks the system whether it is the default. The first check that finds another
/// browser in OpenArc's place tells the person; a notice left unanswered comes once more a day later. A browser that
/// was never the default, one the person handed the links back from, and one whose notice was answered say nothing.
/// With the setting off (`enabled`) nothing is told, now or after it turns on again.
#[uniffi::export(name = "core_default_browser_hold_check")]
pub fn hold_check(
    state: CoreDefaultBrowserHoldState,
    is_default: bool,
    enabled: bool,
    now: f64,
) -> CoreDefaultBrowserHoldCheck {
    use CoreDefaultBrowserHoldStage::*;
    let quiet = |stage: CoreDefaultBrowserHoldStage| CoreDefaultBrowserHoldCheck {
        state: if stage == state.stage { state } else { CoreDefaultBrowserHoldState { stage, since: now } },
        tell: false,
    };
    let told = |stage: CoreDefaultBrowserHoldStage| CoreDefaultBrowserHoldCheck {
        state: CoreDefaultBrowserHoldState { stage, since: now },
        tell: true,
    };
    // A clock set back delays the reminder.
    let elapsed = (now - state.since).max(0.);
    match (state.stage, is_default) {
        // Until the person picks another browser, the hand-over they asked for is still to come.
        (Leaving, true) => quiet(Leaving),
        (_, true) => quiet(Held),
        (Held, false) if enabled => told(Lost),
        (Held | Leaving, false) => quiet(Settled),
        (Lost, false) if !enabled => quiet(Settled),
        (Lost, false) if elapsed >= LOSS_REMINDER_DELAY => told(Settled),
        (stage, false) => quiet(stage),
    }
}

/// The person answered the notice, either way: nothing more is told until OpenArc is the default again. An answer to
/// a notice that outlived its loss changes nothing.
#[uniffi::export(name = "core_default_browser_hold_answered")]
pub fn hold_answered(state: CoreDefaultBrowserHoldState, now: f64) -> CoreDefaultBrowserHoldState {
    match state.stage {
        CoreDefaultBrowserHoldStage::Lost => {
            CoreDefaultBrowserHoldState { stage: CoreDefaultBrowserHoldStage::Settled, since: now }
        }
        _ => state,
    }
}

/// The person asked OpenArc to hand the links back to another browser (Switch Back): losing them is no news.
#[uniffi::export(name = "core_default_browser_hold_leaving")]
pub fn hold_leaving(now: f64) -> CoreDefaultBrowserHoldState {
    CoreDefaultBrowserHoldState { stage: CoreDefaultBrowserHoldStage::Leaving, since: now }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CoreDefaultBrowserPromptStage::*;

    const DAY: f64 = 24. * 60. * 60.;

    fn state(stage: CoreDefaultBrowserPromptStage, since: f64) -> CoreDefaultBrowserPromptState {
        CoreDefaultBrowserPromptState { stage, since }
    }

    #[test]
    fn names_round_trip() {
        for stage in [None, Skipped, Trial, Done] {
            assert_eq!(stage_named(Some(stage_name(stage))), stage);
        }
        assert_eq!(stage_named(Option::None), None);
        assert_eq!(stage_named(Some("later".into())), None);
    }

    #[test]
    fn the_welcome_passed_over_asks_later() {
        assert_eq!(after_welcome(state(None, 0.), false, 100.), state(Skipped, 100.));
        assert_eq!(after_welcome(state(None, 0.), true, 100.), state(Done, 100.));
        // A welcome shown again later changes nothing.
        assert_eq!(after_welcome(state(Trial, 5.), false, 100.), state(Trial, 5.));
        assert_eq!(after_welcome(state(Done, 5.), false, 100.), state(Done, 5.));
    }

    #[test]
    fn a_day_later_asks_to_try_once() {
        let skipped = state(Skipped, 1000.);
        assert_eq!(check(skipped, false, true, 1000. + DAY - 1.).ask, Option::None);
        let due = check(skipped, false, true, 1000. + DAY);
        assert_eq!(due.ask, Some(CoreDefaultBrowserAsk::TryForAWeek));
        // Stored as answered before it shows: the next check asks nothing.
        assert_eq!(due.state.stage, Done);
        assert_eq!(check(due.state, false, true, 1000. + 30. * DAY).ask, Option::None);
    }

    #[test]
    fn trying_for_a_week_asks_to_keep() {
        let answer = answered(CoreDefaultBrowserAsk::TryForAWeek, Some(0), 0.);
        assert_eq!(answer.change, CoreDefaultBrowserChange::StartTrial);
        let trial = answer.state;
        assert_eq!(trial, state(Trial, 0.));
        assert_eq!(check(trial, true, true, 7. * DAY - 1.).ask, Option::None);
        let due = check(trial, true, true, 7. * DAY);
        assert_eq!(due.ask, Some(CoreDefaultBrowserAsk::KeepAsDefault));
        assert_eq!(due.state.stage, Done);
        let keep = answered(CoreDefaultBrowserAsk::KeepAsDefault, Some(0), 9.);
        assert_eq!(keep.state, state(Done, 9.));
        assert_eq!(keep.change, CoreDefaultBrowserChange::Unchanged);
        let back = answered(CoreDefaultBrowserAsk::KeepAsDefault, Some(1), 9.);
        assert_eq!(back.state, state(Done, 9.));
        assert_eq!(back.change, CoreDefaultBrowserChange::SwitchBack);
    }

    #[test]
    fn closing_either_question_or_declining_a_trial_never_changes_the_browser() {
        use CoreDefaultBrowserAsk::*;
        let unchanged =
            CoreDefaultBrowserPromptAnswer { state: state(Done, 3.), change: CoreDefaultBrowserChange::Unchanged };
        assert_eq!(answered(TryForAWeek, Some(1), 3.), unchanged);
        for ask in [TryForAWeek, KeepAsDefault] {
            for button in [Option::None, Some(2), Some(u32::MAX)] {
                assert_eq!(answered(ask, button, 3.), unchanged);
            }
        }
    }

    #[test]
    fn the_default_changed_elsewhere_ends_it_quietly() {
        assert_eq!(
            check(state(Skipped, 0.), true, true, 10.),
            CoreDefaultBrowserPromptCheck { state: state(Done, 10.), ask: Option::None }
        );
        assert_eq!(
            check(state(Trial, 0.), false, true, 10.),
            CoreDefaultBrowserPromptCheck { state: state(Done, 10.), ask: Option::None }
        );
    }

    #[test]
    fn the_setting_off_waits() {
        let skipped = state(Skipped, 0.);
        assert_eq!(
            check(skipped, false, false, 30. * DAY),
            CoreDefaultBrowserPromptCheck { state: skipped, ask: Option::None }
        );
    }

    #[test]
    fn nothing_to_ask_before_the_welcome_or_after_the_end() {
        for stage in [None, Done] {
            assert_eq!(check(state(stage, 0.), false, true, 100. * DAY).ask, Option::None);
        }
    }

    #[test]
    fn due_only_when_a_question_can_come() {
        assert!(!due(state(Skipped, 0.), true, DAY - 1.));
        assert!(due(state(Skipped, 0.), true, DAY));
        assert!(!due(state(Skipped, 0.), false, DAY));
        assert!(!due(state(Trial, 0.), true, DAY));
        assert!(due(state(Trial, 0.), true, 7. * DAY));
        assert!(!due(state(Done, 0.), true, 70. * DAY));
        assert!(!due(state(None, 0.), true, 70. * DAY));
    }

    #[test]
    fn a_clock_set_back_waits() {
        assert_eq!(check(state(Skipped, 10. * DAY), false, true, 0.).ask, Option::None);
    }

    fn hold(stage: CoreDefaultBrowserHoldStage, since: f64) -> CoreDefaultBrowserHoldState {
        CoreDefaultBrowserHoldState { stage, since }
    }

    #[test]
    fn hold_names_round_trip() {
        use CoreDefaultBrowserHoldStage::*;
        for stage in [Unknown, Held, Lost, Settled, Leaving] {
            assert_eq!(hold_stage_named(Some(hold_stage_name(stage))), stage);
        }
        assert_eq!(hold_stage_named(Option::None), Unknown);
        assert_eq!(hold_stage_named(Some("default".into())), Unknown);
    }

    #[test]
    fn losing_the_default_is_told_once_and_once_more_a_day_later() {
        use CoreDefaultBrowserHoldStage::*;
        let held = hold_check(hold(Unknown, 0.), true, true, 10.);
        assert_eq!(held, CoreDefaultBrowserHoldCheck { state: hold(Held, 10.), tell: false });
        // Still the default: the stage keeps its date.
        assert_eq!(hold_check(held.state, true, true, 50.).state, hold(Held, 10.));
        let lost = hold_check(held.state, false, true, 100.);
        assert_eq!(lost, CoreDefaultBrowserHoldCheck { state: hold(Lost, 100.), tell: true });
        let waiting = hold_check(lost.state, false, true, 100. + DAY - 1.);
        assert_eq!(waiting, CoreDefaultBrowserHoldCheck { state: hold(Lost, 100.), tell: false });
        let reminded = hold_check(lost.state, false, true, 100. + DAY);
        assert_eq!(reminded, CoreDefaultBrowserHoldCheck { state: hold(Settled, 100. + DAY), tell: true });
        assert!(!hold_check(reminded.state, false, true, 100. + 90. * DAY).tell);
    }

    #[test]
    fn an_answer_stops_the_reminder_until_openarc_is_the_default_again() {
        use CoreDefaultBrowserHoldStage::*;
        let answered = hold_answered(hold(Lost, 100.), 200.);
        assert_eq!(answered, hold(Settled, 200.));
        assert!(!hold_check(answered, false, true, 200. + 30. * DAY).tell);
        // The default again, then lost again: told again.
        let held = hold_check(answered, true, true, 300.);
        assert_eq!(held.state, hold(Held, 300.));
        assert!(hold_check(held.state, false, true, 400.).tell);
        // A notice answered after OpenArc became the default again changes nothing.
        assert_eq!(hold_answered(held.state, 500.), held.state);
    }

    #[test]
    fn a_browser_never_the_default_says_nothing() {
        use CoreDefaultBrowserHoldStage::*;
        let check = hold_check(hold(Unknown, 0.), false, true, 30. * DAY);
        assert_eq!(check, CoreDefaultBrowserHoldCheck { state: hold(Unknown, 0.), tell: false });
    }

    #[test]
    fn handing_the_links_back_is_no_news() {
        use CoreDefaultBrowserHoldStage::*;
        let leaving = hold_leaving(100.);
        // The system's picker is still open: OpenArc is the default a little longer.
        let still = hold_check(leaving, true, true, 200.);
        assert_eq!(still, CoreDefaultBrowserHoldCheck { state: hold(Leaving, 100.), tell: false });
        let gone = hold_check(still.state, false, true, 300.);
        assert_eq!(gone, CoreDefaultBrowserHoldCheck { state: hold(Settled, 300.), tell: false });
        assert!(!hold_check(gone.state, false, true, 300. + 30. * DAY).tell);
    }

    #[test]
    fn the_setting_off_tells_nothing_now_or_later() {
        use CoreDefaultBrowserHoldStage::*;
        let lost = hold_check(hold(Held, 0.), false, false, 100.);
        assert_eq!(lost, CoreDefaultBrowserHoldCheck { state: hold(Settled, 100.), tell: false });
        assert!(!hold_check(lost.state, false, true, 200.).tell);
        // Turned off between the notice and its reminder.
        let silenced = hold_check(hold(Lost, 0.), false, false, 2. * DAY);
        assert_eq!(silenced, CoreDefaultBrowserHoldCheck { state: hold(Settled, 2. * DAY), tell: false });
    }

    #[test]
    fn a_clock_set_back_delays_the_reminder() {
        use CoreDefaultBrowserHoldStage::*;
        assert!(!hold_check(hold(Lost, 10. * DAY), false, true, 0.).tell);
    }
}
