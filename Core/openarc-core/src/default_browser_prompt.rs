//! After a skipped welcome, offer a week as the default browser. Ask once at the end of the week.
//! Both interfaces persist each question as done before showing it, even if the app quits during the dialog.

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
}
