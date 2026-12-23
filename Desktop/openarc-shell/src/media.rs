//! What the tabs play, and the mini players the sidebar shows for it, as the AppKit model's `BrowserTabMedia` keeps
//! them: a tab off screen whose media has played with sound gets a player above the dock that stays while its media
//! plays or can resume. Close hides it until the media plays again; a video in Picture in Picture has the floating
//! window instead; a tab recording the camera or microphone gets a call's player.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use crate::engine::MediaAction;

/// How the person left a Picture in Picture window with the shell's controls, which the tab reads when its page
/// reports the video out of it: Back to Tab shows the tab; Minimize leaves the video playing behind its mini player;
/// Close pauses it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureInPictureExit {
    BackToTab,
    Minimize,
    Close,
}

/// Where a tab's video coming out of Picture in Picture leaves the person.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PictureInPictureEnd {
    /// Where they are: the video is still in the window, or left it without them going to its tab.
    #[default]
    Stays,
    /// The video came back playing and no button of the shell says why: a window without the shell's controls went
    /// back to its tab, or the tab was selected and took its video out.
    Returned,
    /// Back to Tab was pressed: they want the tab in front of them, whichever app or tab they were in.
    BackToTab,
}

/// The page reports the end within this time of the press.
const EXIT_LIFETIME: Duration = Duration::from_secs(5);

thread_local! {
    static PENDING_EXIT: Cell<Option<(PictureInPictureExit, Instant)>> = const { Cell::new(None) };
}

/// Notes the button that closes a Picture in Picture window.
pub fn record_picture_in_picture_exit(exit: PictureInPictureExit) {
    PENDING_EXIT.set(Some((exit, Instant::now())));
}

/// The exit pressed lately, which only one ending reads.
fn take_picture_in_picture_exit() -> Option<PictureInPictureExit> {
    PENDING_EXIT.take().filter(|(_, at)| at.elapsed() < EXIT_LIFETIME).map(|(exit, _)| exit)
}

/// The sidebar keeps to two mini players.
pub const MAXIMUM_PLAYERS: usize = 2;

/// A call's microphone and camera, as the page's Media Session offers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallControls {
    pub can_toggle_microphone: bool,
    pub can_toggle_camera: bool,
    pub microphone_on: bool,
    pub camera_on: bool,
}

/// What a tab's page plays, as its engine reports it. Present while media plays or can resume.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaState {
    pub playing: bool,
    /// The playing media has sound: unmuted, with volume and an audio track.
    pub audible: bool,
    pub video: bool,
    pub has_previous_track: bool,
    pub has_next_track: bool,
    pub in_picture_in_picture: bool,
    pub call: Option<CallControls>,
    /// The Media Session title, or empty.
    pub title: String,
}

/// What one mini player shows.
#[derive(Clone, Debug, PartialEq)]
pub struct MiniPlayerItem {
    pub tab_id: String,
    pub title: String,
    pub url: String,
    pub playing: bool,
    pub has_previous_track: bool,
    pub has_next_track: bool,
    pub muted: bool,
    pub volume: f64,
    /// A video, which the player can send back to Picture in Picture.
    pub video: bool,
    /// A call's player: microphone and camera instead of the tracks and play.
    pub call: Option<CallControls>,
}

/// What an engine reported last for a tab, before it makes a [`MediaState`].
#[derive(Clone, Debug, Default, PartialEq)]
struct Reported {
    audible: bool,
    playing: bool,
    paused: bool,
    video: bool,
    title: String,
    picture_in_picture: bool,
}

/// A tab as the players see it: whether it is still open, its title and address.
pub trait MediaTabs {
    fn exists(&self, tab: &str) -> bool;
    fn title_and_url(&self, tab: &str) -> Option<(String, String)>;
    fn muted(&self, tab: &str) -> bool;
}

/// Every tab's media in one window.
#[derive(Default)]
pub struct TabMedia {
    reported: HashMap<String, Reported>,
    states: HashMap<String, MediaState>,
    /// When each tab's media first played with sound: newer players come first.
    start_order: HashMap<String, u64>,
    next_start_order: u64,
    dismissed: HashSet<String>,
    volumes: HashMap<String, f64>,
    /// Tabs whose video the shell asked into Picture in Picture.
    picture_in_picture: HashSet<String>,
    capturing: HashSet<String>,
    shared_by_capturer: HashMap<String, String>,
}

impl TabMedia {
    pub fn state(&self, tab: &str) -> Option<&MediaState> {
        self.states.get(tab)
    }

    /// The engine reported what the tab's page plays. Says whether its Picture in Picture window closed and the
    /// shell shows the tab for it.
    pub fn media_changed(
        &mut self,
        tab: &str,
        audible: bool,
        playing: bool,
        paused: bool,
        video: bool,
        title: String,
    ) -> PictureInPictureEnd {
        let reported = self.reported.entry(tab.to_owned()).or_default();
        reported.audible = audible;
        reported.playing = playing;
        reported.paused = paused;
        reported.video = video;
        reported.title = title;
        self.apply(tab)
    }

    /// A video of the tab's page went into Picture in Picture or came out. As [`Self::media_changed`].
    pub fn picture_in_picture_changed(&mut self, tab: &str, active: bool) -> PictureInPictureEnd {
        self.reported.entry(tab.to_owned()).or_default().picture_in_picture = active;
        self.apply(tab)
    }

    fn apply(&mut self, tab: &str) -> PictureInPictureEnd {
        let reported = self.reported.get(tab).cloned().unwrap_or_default();
        let state = (reported.playing || reported.paused).then(|| MediaState {
            playing: reported.playing,
            audible: reported.audible,
            video: reported.video,
            has_previous_track: false,
            has_next_track: false,
            in_picture_in_picture: reported.picture_in_picture,
            call: None,
            title: reported.title.clone(),
        });
        self.set_state(tab, state)
    }

    /// A tab's media state, as the AppKit model's `handleMediaStateChange` takes it.
    pub fn set_state(&mut self, tab: &str, state: Option<MediaState>) -> PictureInPictureEnd {
        let mut end = PictureInPictureEnd::Stays;
        if self.states.get(tab).is_some_and(|known| known.in_picture_in_picture)
            && !state.as_ref().is_some_and(|state| state.in_picture_in_picture)
        {
            // The window closed: the button that closed it says whether the tab shows. Only Back to Tab shows it;
            // Minimize leaves the video playing behind the mini player, Close pauses it there. A window without the
            // shell's controls pauses on close, so a video that keeps playing came back through "back to tab".
            // Another tab's video in the one window keeps this tab where it is: going back would push that one out in
            // turn.
            self.picture_in_picture.remove(tab);
            let taken_over = self.picture_in_picture.iter().any(|other| other != tab)
                || self.states.iter().any(|(other, known)| other != tab && known.in_picture_in_picture);
            end = match take_picture_in_picture_exit() {
                Some(PictureInPictureExit::BackToTab) => PictureInPictureEnd::BackToTab,
                Some(PictureInPictureExit::Minimize | PictureInPictureExit::Close) => PictureInPictureEnd::Stays,
                None if state.as_ref().is_some_and(|state| state.playing) && !taken_over => {
                    PictureInPictureEnd::Returned
                }
                None => PictureInPictureEnd::Stays,
            };
        }
        let Some(state) = state else {
            self.states.remove(tab);
            self.start_order.remove(tab);
            self.dismissed.remove(tab);
            return end;
        };
        if state.playing && !self.states.get(tab).is_some_and(|known| known.playing) {
            self.dismissed.remove(tab);
        }
        // Media gets a mini player once it has played with sound.
        if state.playing && state.audible && !self.start_order.contains_key(tab) {
            self.next_start_order += 1;
            self.start_order.insert(tab.to_owned(), self.next_start_order);
        }
        self.states.insert(tab.to_owned(), state);
        end
    }

    /// The tab's page started or stopped recording.
    pub fn capture_changed(&mut self, tab: &str, capturing: bool) {
        if capturing {
            if !self.capturing.contains(tab) {
                self.dismissed.remove(tab);
            }
            self.capturing.insert(tab.to_owned());
        } else {
            self.capturing.remove(tab);
        }
    }

    /// The tab closed: its media goes with it.
    pub fn forget(&mut self, tab: &str) {
        self.reported.remove(tab);
        self.set_state(tab, None);
        self.capturing.remove(tab);
        self.shared_by_capturer.retain(|owner, target| owner != tab && target != tab);
        self.picture_in_picture.remove(tab);
        self.volumes.remove(tab);
    }

    /// A tab plays media, has a video in Picture in Picture or records the camera or microphone: a downloaded update
    /// waits for it before installing while the computer is idle.
    pub fn active(&self) -> bool {
        self.states.values().any(|state| state.playing || state.in_picture_in_picture)
            || self.reported.values().any(|state| state.picture_in_picture)
            || !self.shared_by_capturer.is_empty()
            || !self.capturing.is_empty()
            || !self.picture_in_picture.is_empty()
    }

    /// The tab's page records the camera or microphone: it is in a call.
    pub fn capturing(&self, tab: &str) -> bool {
        self.capturing.contains(tab) || self.shared_by_capturer.contains_key(tab)
    }

    pub fn tab_share_changed(&mut self, capturer: String, shared: Option<String>) {
        if let Some(shared) = shared {
            self.shared_by_capturer.insert(capturer, shared);
        } else {
            self.shared_by_capturer.remove(&capturer);
        }
    }

    /// A row cannot identify which call would get the new page when more than one is sharing.
    pub fn share_recipient(&self, tab: &str) -> Option<&str> {
        if self.shared_by_capturer.len() != 1 {
            return None;
        }
        let (owner, shared) = self.shared_by_capturer.iter().next()?;
        (owner != tab && shared != tab).then_some(owner.as_str())
    }

    /// The tab plays media, is in Picture in Picture or a call, or captures: it never sleeps in the background.
    pub fn keeps_awake(&self, tab: &str) -> bool {
        self.capturing(tab)
            || self.shared_by_capturer.values().any(|source| source == tab)
            || self.in_picture_in_picture(tab)
            || self.states.get(tab).is_some_and(|state| state.playing || state.call.is_some())
    }

    /// Tabs playing media with sound.
    pub fn audible(&self, tab: &str) -> bool {
        self.states.get(tab).is_some_and(|state| state.playing && state.audible)
    }

    pub fn in_picture_in_picture(&self, tab: &str) -> bool {
        self.picture_in_picture.contains(tab) || self.states.get(tab).is_some_and(|state| state.in_picture_in_picture)
    }

    /// The tabs with a mini player, newest first: tabs off screen (`visible` are on it) whose media has played with
    /// sound and still plays or can resume, calls first.
    pub fn player_tabs(&self, visible: &[String], tabs: &impl MediaTabs) -> Vec<String> {
        let shown = |tab: &String| visible.contains(tab) || self.dismissed.contains(tab) || !tabs.exists(tab);
        let order = |tab: &String| self.start_order.get(tab).copied().unwrap_or(0);
        let mut calls: Vec<String> = self.capturing.iter().filter(|tab| !shown(tab)).cloned().collect();
        calls.sort_by(|a, b| order(b).cmp(&order(a)).then_with(|| a.cmp(b)));
        let mut media: Vec<String> = self
            .states
            .iter()
            .filter(|(tab, state)| {
                self.start_order.contains_key(*tab)
                    && !shown(tab)
                    && !(state.video && self.in_picture_in_picture(tab))
                    && !calls.contains(tab)
            })
            .map(|(tab, _)| tab.clone())
            .collect();
        media.sort_by_key(|tab| std::cmp::Reverse(order(tab)));
        calls.extend(media);
        calls
    }

    /// What the mini players show, two at most.
    pub fn items(&self, visible: &[String], tabs: &impl MediaTabs) -> Vec<MiniPlayerItem> {
        self.player_tabs(visible, tabs)
            .into_iter()
            .take(MAXIMUM_PLAYERS)
            .filter_map(|tab| {
                let state = self.states.get(&tab);
                let call = self.capturing.contains(&tab);
                let (title, url) = tabs.title_and_url(&tab)?;
                if state.is_none() && !call {
                    return None;
                }
                Some(MiniPlayerItem {
                    title: state.map(|state| state.title.clone()).filter(|title| !title.is_empty()).unwrap_or(title),
                    url,
                    playing: state.is_some_and(|state| state.playing),
                    has_previous_track: state.is_some_and(|state| state.has_previous_track),
                    has_next_track: state.is_some_and(|state| state.has_next_track),
                    muted: tabs.muted(&tab),
                    volume: self.volumes.get(&tab).copied().unwrap_or(1.),
                    video: !call && state.is_some_and(|state| state.video),
                    call: call.then(|| {
                        state.and_then(|state| state.call).unwrap_or(CallControls {
                            can_toggle_microphone: false,
                            can_toggle_camera: false,
                            microphone_on: true,
                            camera_on: true,
                        })
                    }),
                    tab_id: tab,
                })
            })
            .collect()
    }

    /// Whether a control reaches the tab's page: media it knows, play always, a call's toggle only where its page
    /// handles it.
    pub fn can_control(&self, tab: &str, action: MediaAction) -> bool {
        let state = self.states.get(tab);
        if state.is_none() && action != MediaAction::Play {
            return false;
        }
        match action {
            MediaAction::ToggleMicrophone => {
                state.and_then(|state| state.call).is_some_and(|call| call.can_toggle_microphone)
            }
            MediaAction::ToggleCamera => state.and_then(|state| state.call).is_some_and(|call| call.can_toggle_camera),
            _ => true,
        }
    }

    /// The mini player's close button: hidden until the tab plays anew.
    pub fn dismiss(&mut self, tab: &str) {
        if self.states.contains_key(tab) || self.capturing.contains(tab) {
            self.dismissed.insert(tab.to_owned());
        }
    }

    pub fn set_volume(&mut self, tab: &str, volume: f64) {
        self.volumes.insert(tab.to_owned(), volume.clamp(0., 1.));
    }

    /// The mini player's Picture in Picture button: whether the tab's paused or playing video may go back to the
    /// floating window; it gives way to the window while the engine moves it.
    pub fn return_to_picture_in_picture(&mut self, tab: &str, visible: &[String]) -> bool {
        let Some(state) = self.states.get(tab) else { return false };
        if !state.video || state.in_picture_in_picture || visible.iter().any(|shown| shown == tab) {
            return false;
        }
        self.picture_in_picture.insert(tab.to_owned());
        true
    }

    /// Leaving a tab whose video plays moves it to Picture in Picture: whether to ask its page. Coming back to a tab
    /// the shell moved there takes it out: whether to ask that page.
    pub fn picture_in_picture_on_switch(
        &mut self,
        leaving: Option<&str>,
        entering: Option<&str>,
        staying_visible: bool,
    ) -> (bool, bool) {
        if leaving == entering {
            return (false, false);
        }
        let take_out = entering.is_some_and(|tab| self.picture_in_picture.remove(tab));
        let Some(leaving) = leaving else { return (false, take_out) };
        let playing_video = self.states.get(leaving).is_some_and(|state| state.playing && state.video);
        if !playing_video || staying_visible {
            return (false, take_out);
        }
        self.picture_in_picture.insert(leaving.to_owned());
        (true, take_out)
    }

    /// The window went out of the person's sight, behind another app or into the Dock: the tab on screen (`visible`,
    /// the selected one first) whose page to ask for Picture in Picture. Unlike a tab switch, this happens many times
    /// an hour, so a silent video, an advertisement's or a page's background, stays in its page, and a video already
    /// in the one window is not pushed out.
    pub fn picture_in_picture_on_leaving_window(&mut self, visible: &[String]) -> Option<String> {
        if !self.picture_in_picture.is_empty() || self.states.values().any(|state| state.in_picture_in_picture) {
            return None;
        }
        let plays = |tab: &&String| {
            self.start_order.contains_key(*tab)
                && self.states.get(*tab).is_some_and(|state| state.playing && state.video)
        };
        let tab = visible.iter().find(plays)?.clone();
        self.picture_in_picture.insert(tab.clone());
        Some(tab)
    }

    /// The window is back in sight: the tabs on screen whose video the shell moved to Picture in Picture, to ask to
    /// take it out.
    pub fn picture_in_picture_on_returning_to_window(&mut self, visible: &[String]) -> Vec<String> {
        visible.iter().filter(|tab| self.picture_in_picture.remove(*tab)).cloned().collect()
    }

    /// Whether the shell still waits for the tab's video to go to Picture in Picture.
    pub fn asked_picture_in_picture(&self, tab: &str) -> bool {
        self.picture_in_picture.contains(tab)
    }

    /// A page that refused Picture in Picture, or had no video, keeps its mini player.
    pub fn picture_in_picture_refused(&mut self, tab: &str) -> bool {
        if self.states.get(tab).is_some_and(|state| state.in_picture_in_picture) {
            return false;
        }
        self.picture_in_picture.remove(tab)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tabs(Vec<&'static str>, HashSet<&'static str>);

    impl MediaTabs for Tabs {
        fn exists(&self, tab: &str) -> bool {
            self.0.contains(&tab)
        }
        fn title_and_url(&self, tab: &str) -> Option<(String, String)> {
            self.exists(tab).then(|| (format!("Tab {tab}"), format!("https://{tab}.example/")))
        }
        fn muted(&self, tab: &str) -> bool {
            self.1.contains(tab)
        }
    }

    fn tabs() -> Tabs {
        Tabs(vec!["x", "y", "z"], HashSet::new())
    }

    fn visible(tab: &str) -> Vec<String> {
        vec![tab.to_owned()]
    }

    fn play(media: &mut TabMedia, tab: &str, audible: bool, playing: bool) {
        media.set_state(
            tab,
            Some(MediaState { playing, audible, has_next_track: true, title: "Song".into(), ..Default::default() }),
        );
    }

    #[test]
    fn tabs_off_screen_with_sound_get_players_that_stay_while_paused() {
        let tabs = tabs();
        let mut media = TabMedia::default();
        play(&mut media, "x", true, true);
        assert!(media.audible("x"));
        assert!(media.player_tabs(&visible("x"), &tabs).is_empty(), "the tab on screen has no player");
        assert_eq!(media.player_tabs(&visible("y"), &tabs), ["x"]);
        let item = &media.items(&visible("y"), &tabs)[0];
        assert!(item.title == "Song" && item.playing && item.has_next_track);

        // Paused media keeps its player; media that never had sound gets none.
        play(&mut media, "x", false, false);
        assert_eq!(media.player_tabs(&visible("y"), &tabs), ["x"]);
        assert!(!media.audible("x"));
        play(&mut media, "z", false, true);
        assert_eq!(media.player_tabs(&visible("y"), &tabs), ["x"]);

        // Close hides it until the media plays again.
        media.dismiss("x");
        assert!(media.player_tabs(&visible("y"), &tabs).is_empty());
        play(&mut media, "x", true, true);
        assert_eq!(media.player_tabs(&visible("y"), &tabs), ["x"]);

        // Newest first; stopped media and closed tabs drop out.
        play(&mut media, "z", true, true);
        assert_eq!(media.player_tabs(&visible("y"), &tabs), ["z", "x"]);
        media.set_state("z", None);
        assert_eq!(media.player_tabs(&visible("y"), &tabs), ["x"]);
        media.forget("x");
        assert!(media.state("x").is_none());
    }

    #[test]
    fn an_engine_report_without_playing_or_paused_media_has_no_state() {
        let tabs = tabs();
        let mut media = TabMedia::default();
        media.media_changed("x", true, false, false, false, String::new());
        assert!(media.state("x").is_none());
        media.media_changed("x", true, true, false, false, String::new());
        assert_eq!(media.items(&visible("y"), &tabs)[0].title, "Tab x", "without a session title, the tab's");
    }

    #[test]
    fn closing_the_picture_in_picture_window_brings_the_player_back() {
        let tabs = tabs();
        let mut media = TabMedia::default();
        media.media_changed("x", true, true, false, true, String::new());
        assert_eq!(media.picture_in_picture_changed("x", true), PictureInPictureEnd::Stays);
        assert!(media.in_picture_in_picture("x"));
        assert!(media.player_tabs(&visible("y"), &tabs).is_empty());
        // Closing pauses the video: it stays behind its player.
        media.media_changed("x", true, false, true, true, String::new());
        assert_eq!(media.picture_in_picture_changed("x", false), PictureInPictureEnd::Stays);
        assert_eq!(media.player_tabs(&visible("y"), &tabs), ["x"]);
        // Back to tab keeps it playing: the shell shows the tab.
        media.media_changed("x", true, true, false, true, String::new());
        media.picture_in_picture_changed("x", true);
        assert_eq!(media.picture_in_picture_changed("x", false), PictureInPictureEnd::Returned);
    }

    #[test]
    fn the_button_that_closed_the_window_decides_whether_the_tab_shows() {
        let mut media = TabMedia::default();
        media.media_changed("x", true, true, false, true, String::new());
        media.picture_in_picture_changed("x", true);
        // Minimize keeps the video playing behind its player, where the person is.
        record_picture_in_picture_exit(PictureInPictureExit::Minimize);
        assert_eq!(media.picture_in_picture_changed("x", false), PictureInPictureEnd::Stays);
        media.picture_in_picture_changed("x", true);
        record_picture_in_picture_exit(PictureInPictureExit::BackToTab);
        media.media_changed("x", true, false, true, true, String::new());
        assert_eq!(
            media.picture_in_picture_changed("x", false),
            PictureInPictureEnd::BackToTab,
            "back to tab shows it even paused"
        );
    }

    #[test]
    fn a_video_pushed_out_of_picture_in_picture_by_another_stays_behind() {
        let mut media = TabMedia::default();
        media.media_changed("x", true, true, false, true, String::new());
        media.media_changed("y", true, true, false, true, String::new());
        media.picture_in_picture_changed("x", true);
        assert_eq!(media.picture_in_picture_on_switch(Some("y"), Some("z"), false), (true, false));
        media.picture_in_picture_changed("y", true);
        assert_eq!(
            media.picture_in_picture_changed("x", false),
            PictureInPictureEnd::Stays,
            "not back to x, which would push y out in turn"
        );
    }

    #[test]
    fn leaving_the_window_moves_a_video_with_sound_out_and_coming_back_ends_it() {
        let mut media = TabMedia::default();
        media.media_changed("quiet", false, true, false, true, String::new());
        assert_eq!(media.picture_in_picture_on_leaving_window(&visible("quiet")), None, "it never had sound");
        media.media_changed("x", true, true, false, true, String::new());
        assert_eq!(media.picture_in_picture_on_leaving_window(&visible("quiet")), None, "x is not on screen");
        let split = ["quiet".to_owned(), "x".to_owned()];
        assert_eq!(media.picture_in_picture_on_leaving_window(&split).as_deref(), Some("x"));
        media.picture_in_picture_changed("x", true);
        assert_eq!(media.picture_in_picture_on_leaving_window(&split), None, "already there");
        assert_eq!(media.picture_in_picture_on_returning_to_window(&split), ["x"]);
        assert_eq!(media.picture_in_picture_changed("x", false), PictureInPictureEnd::Returned);

        // A window the person opened stays when they come back, and is not pushed out when they leave.
        media.picture_in_picture_changed("x", true);
        assert_eq!(media.picture_in_picture_on_leaving_window(&split), None);
        assert!(media.picture_in_picture_on_returning_to_window(&split).is_empty());
        media.picture_in_picture_changed("x", false);

        media.media_changed("x", true, false, true, true, String::new());
        assert_eq!(media.picture_in_picture_on_leaving_window(&split), None, "paused");
    }

    #[test]
    fn a_video_player_sends_the_video_back_to_picture_in_picture() {
        let tabs = tabs();
        let mut media = TabMedia::default();
        media.media_changed("x", true, true, false, true, String::new());
        media.media_changed("x", true, false, true, true, String::new());
        assert!(media.items(&visible("y"), &tabs)[0].video);
        assert!(media.return_to_picture_in_picture("x", &visible("y")));
        assert!(media.player_tabs(&visible("y"), &tabs).is_empty(), "the player gives way to the window");
        assert!(media.picture_in_picture_refused("x"));
        assert_eq!(media.player_tabs(&visible("y"), &tabs), ["x"]);
        assert!(!media.return_to_picture_in_picture("y", &visible("x")), "no video, no window");
    }

    #[test]
    fn leaving_a_playing_video_asks_for_picture_in_picture_and_coming_back_ends_it() {
        let mut media = TabMedia::default();
        media.media_changed("x", true, true, false, true, String::new());
        assert_eq!(media.picture_in_picture_on_switch(Some("x"), Some("y"), true), (false, false), "a split pane");
        assert_eq!(media.picture_in_picture_on_switch(Some("x"), Some("y"), false), (true, false));
        assert_eq!(media.picture_in_picture_on_switch(Some("y"), Some("x"), false), (false, true));
        media.media_changed("y", true, true, false, false, String::new());
        assert_eq!(media.picture_in_picture_on_switch(Some("y"), Some("x"), false), (false, false), "no video");
    }

    #[test]
    fn a_call_off_screen_gets_a_player_with_its_microphone_and_camera() {
        let tabs = tabs();
        let mut media = TabMedia::default();
        media.capture_changed("x", true);
        assert!(media.player_tabs(&visible("x"), &tabs).is_empty(), "the call on screen has no player");
        let item = &media.items(&visible("y"), &tabs)[0];
        assert_eq!(item.tab_id, "x");
        assert_eq!(
            item.call,
            Some(CallControls {
                can_toggle_microphone: false,
                can_toggle_camera: false,
                microphone_on: true,
                camera_on: true
            })
        );
        assert!(!media.can_control("x", MediaAction::ToggleMicrophone), "without the page's handler");
        assert!(media.can_control("x", MediaAction::Play));
        media.dismiss("x");
        assert!(media.player_tabs(&visible("y"), &tabs).is_empty());
        media.capture_changed("x", false);
        media.capture_changed("x", true);
        assert_eq!(media.player_tabs(&visible("y"), &tabs), ["x"], "a new recording brings the player back");
    }

    #[test]
    fn players_keep_the_volume_and_the_muted_speaker() {
        let mut tabs = tabs();
        tabs.1.insert("x");
        let mut media = TabMedia::default();
        play(&mut media, "x", true, true);
        media.set_volume("x", 0.4);
        let item = &media.items(&visible("y"), &tabs)[0];
        assert!(item.muted && item.volume == 0.4);
        play(&mut media, "y", true, true);
        play(&mut media, "z", true, true);
        assert_eq!(media.items(&[], &tabs).len(), MAXIMUM_PLAYERS, "two at most");
    }

    #[test]
    fn tab_sleep_spares_both_ends_of_a_share_until_the_source_changes_or_stops() {
        let mut media = TabMedia::default();
        media.tab_share_changed("call".into(), Some("first".into()));
        assert!(media.keeps_awake("first"));
        assert!(media.keeps_awake("call"));
        assert!(!media.keeps_awake("next"));
        media.tab_share_changed("call".into(), Some("next".into()));
        assert!(!media.keeps_awake("first"));
        assert!(media.keeps_awake("next"));
        media.capture_changed("call", true);
        media.tab_share_changed("call".into(), None);
        assert!(!media.keeps_awake("next"));
        assert!(media.keeps_awake("call"));
        media.capture_changed("call", false);
        assert!(!media.keeps_awake("call"));
    }

    #[test]
    fn a_share_alone_blocks_idle_and_meet_reuse_until_the_last_source_stops() {
        let mut media = TabMedia::default();
        media.tab_share_changed("call".into(), Some("first".into()));
        assert!(media.active() && media.capturing("call"));
        assert_eq!(media.share_recipient("call"), None);
        assert_eq!(media.share_recipient("first"), None);
        assert_eq!(media.share_recipient("next"), Some("call"));
        media.tab_share_changed("call".into(), Some("next".into()));
        assert_eq!(media.share_recipient("first"), Some("call"));
        media.tab_share_changed("another".into(), Some("other".into()));
        assert_eq!(media.share_recipient("first"), None);
        media.forget("another");
        assert_eq!(media.share_recipient("first"), Some("call"));
        media.capture_changed("call", true);
        media.tab_share_changed("call".into(), None);
        assert!(media.active());
        media.capture_changed("call", false);
        assert!(!media.active());
        media.tab_share_changed("call".into(), Some("next".into()));
        media.forget("next");
        assert!(!media.active());
    }

    #[test]
    fn idle_waits_for_silent_playback_and_picture_in_picture() {
        let mut media = TabMedia::default();
        play(&mut media, "x", false, true);
        assert!(media.active());
        play(&mut media, "x", false, false);
        assert!(!media.active());
        media.picture_in_picture_changed("x", true);
        assert!(media.active());
        media.forget("x");
        assert!(!media.active());
    }
}
