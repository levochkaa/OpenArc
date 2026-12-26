//! Live calendars, as the Mac app's `BrowserCalendars`: a pinned calendar tab (Google Calendar, Outlook, Notion
//! Calendar) with the private iCalendar address the person pasted for it shows its next meeting in its row, with a Join
//! button while the call can be joined, lists the meetings still to come on hover and reminds before each starts.
//! Join Meeting (⌃⌘J) opens the call of the meeting on or about to start. The feed is read with a plain request, no
//! cookies; the meetings stay in memory (`openarc_core::calendar` reads them).

use std::{cell::RefCell, collections::HashSet, time::Duration};

use gpui::{Context, Window};
use openarc_core::{
    calendar::{
        CoreCalendarEvent, CoreCalendarNext, calendar_events, calendar_feed, calendar_feed_url,
        calendar_in_selected_space, calendar_join_target, calendar_next, calendar_reminders, calendar_site,
        set_calendar_feed,
    },
    sync::model::CoreTabPlacement,
};

use super::{BrowserWindow, folder_preview::PreviewItem, folder_preview::PreviewOpen};
use crate::clock::Instant;
use crate::{
    session::{Session, Tab},
    ui::settings::{prefs, t},
};

gpui::actions!(openarc, [JoinMeeting]);

/// A calendar is read again at most this often on its own, and on hover after a minute.
const REFRESH_INTERVAL: Duration = Duration::from_secs(300);
const HOVER_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
/// The rows' captions move on and reminders go out this often.
const TICK_INTERVAL: Duration = Duration::from_secs(20);
/// Meetings are read from half a day back to a day and a half ahead.
const WINDOW_BEFORE: i64 = 12 * 3600;
const WINDOW_AFTER: i64 = 36 * 3600;
/// The hover list shows this many meetings at most.
const MAXIMUM_ITEMS: usize = 8;

/// What a calendar tab knows of its meetings (`BrowserCalendarState`).
#[derive(Clone, Debug, PartialEq)]
enum CalendarState {
    Loading,
    Failed,
    Events(Vec<CoreCalendarEvent>),
}

pub(super) struct CalendarRead {
    feed: String,
    asked: Instant,
    state: CalendarState,
}

thread_local! {
    /// The meetings already reminded of, across windows: one notification per meeting.
    static REMINDED: RefCell<HashSet<String>> = RefCell::default();
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
}

/// A time as the locale writes a short time ("4:10 PM"), in the system's zone.
fn short_time(seconds: i64) -> String {
    let minute = jiff::Timestamp::from_second(seconds)
        .map(|stamp| {
            let local = stamp.to_zoned(jiff::tz::TimeZone::system());
            i32::from(local.hour()) * 60 + i32::from(local.minute())
        })
        .unwrap_or_default();
    openarc_native::page_tools::short_time(minute)
}

/// The row's caption under the meeting's title: Now, "in 12 min", or the time it starts (`calendarCaption`).
pub(crate) fn caption(next: &CoreCalendarNext, time: impl Fn(i64) -> String) -> String {
    if next.ongoing {
        t("browser.calendar.now")
    } else if next.minutes_until <= 60 {
        t("browser.calendar.in_minutes").replace("%d", &next.minutes_until.to_string())
    } else {
        time(next.event.start)
    }
}

/// A meeting's title, or "Meeting" for one without.
pub(crate) fn meeting_title(event: &CoreCalendarEvent) -> String {
    if event.title.trim().is_empty() { t("browser.calendar.untitled") } else { event.title.clone() }
}

/// The reminder's text for a meeting `minutes` away.
pub(crate) fn reminder_body(minutes: i64) -> String {
    if minutes > 0 {
        t("browser.calendar.reminder_soon").replace("%d", &minutes.to_string())
    } else {
        t("browser.calendar.reminder_now")
    }
}

/// The reminder's lead from Settings ▸ General ▸ Remind me before meetings: none for Off.
fn reminder_lead() -> i64 {
    match prefs::choice(prefs::key::MEETING_REMINDER, &["off", "1", "5", "10"], "1") {
        "off" => 0,
        minutes => minutes.parse::<i64>().unwrap_or(1) * 60,
    }
}

/// The hover list's rows for a calendar tab with its feed (`feed`) and what it knows (`state`), each opening in
/// `tab`: the meetings still to come, or one row saying why there are none (`calendarPreviewItems`).
fn preview_items(
    tab: &str,
    home: &str,
    feed: bool,
    state: Option<&CalendarState>,
    now: i64,
    time: impl Fn(i64) -> String,
) -> Vec<PreviewItem> {
    let item = |title: String, opens: PreviewOpen| PreviewItem {
        tab: tab.to_owned(),
        url: None,
        title,
        page_url: home.to_owned(),
        subtitle: None,
        opens,
    };
    if !feed {
        return vec![item(t("browser.calendar.no_feed"), PreviewOpen::CalendarFeedPrompt)];
    }
    match state.unwrap_or(&CalendarState::Loading) {
        CalendarState::Loading => vec![item(t("browser.calendar.loading"), PreviewOpen::Tab)],
        CalendarState::Failed => vec![item(t("browser.calendar.failed"), PreviewOpen::Tab)],
        CalendarState::Events(events) => {
            let coming: Vec<&CoreCalendarEvent> =
                events.iter().filter(|event| !event.all_day && event.end > now).take(MAXIMUM_ITEMS).collect();
            if coming.is_empty() {
                return vec![item(t("browser.calendar.empty"), PreviewOpen::Tab)];
            }
            coming
                .into_iter()
                .map(|event| {
                    let when = if event.start <= now { t("browser.calendar.now") } else { time(event.start) };
                    let opens = event.join_url.clone().map_or(PreviewOpen::Tab, PreviewOpen::NewTab);
                    item(format!("{when}  {}", meeting_title(event)), opens)
                })
                .collect()
        }
    }
}

fn in_selected_space(session: &Session, tab: &Tab) -> bool {
    let selected = &session.selected_space().id;
    calendar_in_selected_space(
        tab.record.placement,
        tab.space_id() == selected,
        session.space_profile(selected).is_none(),
    )
}

impl BrowserWindow {
    /// A pinned calendar tab or Favorite, with or without an address yet (`isCalendarTab`).
    pub(super) fn is_calendar_tab(&self, tab_id: &str) -> bool {
        let Some(tab) = self.session.tab(tab_id) else { return false };
        !self.windows.incognito
            && prefs::flag(prefs::key::CALENDAR_PREVIEWS, true)
            && tab.record.placement != CoreTabPlacement::Temporary
            && calendar_site(tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned())).is_some()
    }

    /// The private address pasted for a calendar tab.
    pub(super) fn calendar_feed(&self, tab_id: &str) -> Option<String> {
        if !self.is_calendar_tab(tab_id) {
            return None;
        }
        calendar_feed(prefs::text(prefs::key::CALENDAR_FEEDS), tab_id.to_owned())
    }

    /// Keeps the address pasted for a calendar tab, or forgets it with `None`, and reads it at once; text that is no
    /// address changes nothing (`setCalendarFeed`).
    pub(super) fn set_calendar_feed(
        &mut self,
        tab_id: &str,
        text: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let url = match text {
            Some(text) => match calendar_feed_url(text.to_owned()) {
                Some(url) => Some(url),
                None => return false,
            },
            None => None,
        };
        let feeds = set_calendar_feed(prefs::text(prefs::key::CALENDAR_FEEDS), tab_id.to_owned(), url);
        prefs::set_text(prefs::key::CALENDAR_FEEDS, feeds.as_deref());
        self.calendars.remove(tab_id);
        self.refresh_calendar(tab_id, REFRESH_INTERVAL, window, cx);
        self.mail_preview_changed(tab_id, window, cx);
        cx.notify();
        true
    }

    /// Asks for a calendar tab's private address, the one kept as the default.
    pub(super) fn ask_for_calendar_feed(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.calendar_feed(tab_id).unwrap_or_default();
        let tab_id = tab_id.to_owned();
        // The prompt runs its own event loop, so it shows outside this update.
        cx.spawn_in(window, async move |this, cx| {
            let answer = crate::ui::dialogs::prompt_explained(
                cx,
                &t("browser.calendar.feed_prompt"),
                &t("browser.calendar.feed_prompt_detail"),
                &current,
            )
            .await;
            let Some(answer) = answer else { return };
            this.update_in(cx, |this, window, cx| {
                this.set_calendar_feed(&tab_id, (!answer.is_empty()).then_some(answer.as_str()), window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Reads a calendar tab's feed, unless it did within `minimum_age`.
    pub(super) fn refresh_calendar(
        &mut self,
        tab_id: &str,
        minimum_age: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(feed) = self.calendar_feed(tab_id) else { return };
        let asked = Instant::now();
        match self.calendars.get_mut(tab_id) {
            Some(entry) if entry.feed == feed => {
                if entry.asked.elapsed() < minimum_age {
                    return;
                }
                entry.asked = asked;
            }
            _ => {
                self.calendars.insert(
                    tab_id.to_owned(),
                    CalendarRead { feed: feed.clone(), state: CalendarState::Loading, asked },
                );
            }
        }
        let tab_id = tab_id.to_owned();
        let zone = openarc_native::page_tools::time_zone();
        cx.spawn_in(window, async move |this, cx| {
            let state = cx
                .background_executor()
                .spawn(async move {
                    let (status, body) = openarc_native::request("GET", &feed, &[("Accept", "text/calendar")], None)?;
                    if !(200..300).contains(&status) {
                        return None;
                    }
                    let reference = now();
                    calendar_events(
                        String::from_utf8_lossy(&body).into_owned(),
                        reference - WINDOW_BEFORE,
                        reference + WINDOW_AFTER,
                        zone,
                    )
                })
                .await
                .map_or(CalendarState::Failed, CalendarState::Events);
            this.update_in(cx, |this, window, cx| {
                let current = this.calendar_feed(&tab_id);
                let Some(entry) = this.calendars.get_mut(&tab_id) else { return };
                if entry.asked != asked || current.as_ref() != Some(&entry.feed) {
                    return;
                }
                entry.state = state;
                this.mail_preview_changed(&tab_id, window, cx);
                this.tick_calendars(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Every calendar tab of the window whose meetings are older than `minimum_age`.
    pub(super) fn refresh_calendars(&mut self, minimum_age: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let tabs: Vec<String> = self.session.tabs().iter().map(|tab| tab.id().to_owned()).collect();
        for tab in tabs {
            self.refresh_calendar(&tab, minimum_age, window, cx);
        }
    }

    /// The pointer came onto a calendar tab: meetings older than a minute are read again.
    pub(super) fn refresh_calendar_on_hover(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_calendar(tab_id, HOVER_REFRESH_INTERVAL, window, cx);
    }

    /// The meetings a calendar tab has, none while it reads or failed.
    pub(super) fn calendar_events_of(&self, tab_id: &str) -> Vec<CoreCalendarEvent> {
        let Some(entry) = self.calendars.get(tab_id) else { return Vec::new() };
        match &entry.state {
            CalendarState::Events(events) if self.calendar_feed(tab_id).as_ref() == Some(&entry.feed) => events.clone(),
            _ => Vec::new(),
        }
    }

    /// What a pinned calendar row shows now, if anything: its meeting on or next.
    pub(super) fn calendar_next_of(&self, tab_id: &str) -> Option<CoreCalendarNext> {
        if !self.calendars.contains_key(tab_id) || !in_selected_space(&self.session, self.session.tab(tab_id)?) {
            return None;
        }
        let events = self.calendar_events_of(tab_id);
        if events.is_empty() {
            return None;
        }
        calendar_next(events, now())
    }

    /// The row's caption for a meeting.
    pub(super) fn calendar_caption(next: &CoreCalendarNext) -> String {
        caption(next, short_time)
    }

    /// The hover list of a calendar tab.
    pub(super) fn calendar_preview_items(&self, tab_id: &str) -> Vec<PreviewItem> {
        let Some(tab) = self.session.tab(tab_id) else { return Vec::new() };
        if !in_selected_space(&self.session, tab) {
            return Vec::new();
        }
        let home = tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned());
        let feed = self.calendar_feed(tab_id);
        let state =
            self.calendars.get(tab_id).filter(|entry| Some(&entry.feed) == feed.as_ref()).map(|entry| &entry.state);
        preview_items(tab_id, &home, feed.is_some(), state, now(), short_time)
    }

    /// A preview can outlive the Space that opened it.
    pub(super) fn open_calendar_preview(
        &mut self,
        tab_id: &str,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session.tab(tab_id).is_some_and(|tab| in_selected_space(&self.session, tab)) {
            self.open_meeting(url, window, cx);
        }
    }

    /// A call opens in a tab of its own, or the tab of the selected Space that already shows it comes forward.
    pub(super) fn open_meeting(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.session.selected_space().id.clone();
        let open = self
            .session
            .tabs()
            .iter()
            .find(|tab| !tab.is_favorite() && tab.url() == url && tab.space_id() == space)
            .map(|tab| tab.id().to_owned());
        if let Some(open) = open {
            self.select_tab(&open, window, cx);
        } else {
            self.session.open_tab(url);
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
        cx.notify();
    }

    /// The call in the selected Space and its profile.
    pub(super) fn meeting_to_join(&self) -> Option<CoreCalendarEvent> {
        let events: Vec<CoreCalendarEvent> = self
            .session
            .tabs()
            .iter()
            .filter(|tab| self.calendars.contains_key(tab.id()) && in_selected_space(&self.session, tab))
            .flat_map(|tab| self.calendar_events_of(tab.id()))
            .collect();
        if events.is_empty() {
            return None;
        }
        calendar_join_target(events, now())
    }

    /// Join Meeting (⌃⌘J): the call of the meeting on or about to start.
    pub(super) fn join_meeting(&mut self, _: &JoinMeeting, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(url) = self.meeting_to_join().and_then(|event| event.join_url) {
            self.open_meeting(&url, window, cx);
        }
    }

    /// Reads the window's calendars now, then every 20 s moves the rows' captions on, reminds of meetings about to
    /// start and reads feeds older than five minutes.
    pub(super) fn start_live_calendars(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_spaceless() {
            return;
        }
        self.refresh_calendars(REFRESH_INTERVAL, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK_INTERVAL).await;
                if this.update_in(cx, |this, window, cx| this.tick_calendars(window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// One tick (`tickCalendars`): feeds due are read, reminders posted, rows redrawn.
    pub(super) fn tick_calendars(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lead = reminder_lead();
        let reference = now();
        let tabs: Vec<(String, String)> = self
            .session
            .tabs()
            .iter()
            .map(|tab| {
                (tab.id().to_owned(), tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned()))
            })
            .collect();
        let mut has_calendars = false;
        for (tab, home) in tabs {
            if self.calendar_feed(&tab).is_none() {
                continue;
            }
            has_calendars = true;
            self.refresh_calendar(&tab, REFRESH_INTERVAL, window, cx);
            if lead == 0 {
                continue;
            }
            let reminded: Vec<String> = REMINDED.with_borrow(|reminded| reminded.iter().cloned().collect());
            for event in calendar_reminders(self.calendar_events_of(&tab), reference, lead, reminded) {
                REMINDED.with_borrow_mut(|reminded| reminded.insert(event.key.clone()));
                let minutes = ((event.start - reference + 59) / 60).max(0);
                let url = event.join_url.clone().unwrap_or_else(|| home.clone());
                let title = meeting_title(&event);
                let body = reminder_body(minutes);
                #[cfg(target_os = "macos")]
                {
                    openarc_native::page_tools::request_notifications();
                    openarc_native::page_tools::notify(&format!("meeting-{}", event.key), &title, &body, &url);
                }
                #[cfg(not(target_os = "macos"))]
                crate::ui::site_notifications::post_link(&format!("meeting-{}", event.key), &title, &body, &url, cx);
            }
        }
        if has_calendars {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(title: &str, start: i64, end: i64, join: Option<&str>) -> CoreCalendarEvent {
        CoreCalendarEvent {
            key: format!("{title}@{start}"),
            title: title.to_owned(),
            start,
            end,
            all_day: false,
            location: String::new(),
            join_url: join.map(str::to_owned),
        }
    }

    #[test]
    fn favorites_and_space_pins_join_the_upcoming_call_only_in_their_profile() {
        use openarc_core::sidebar::{CoreSidebarContainer, CoreSidebarSection};

        let now = "2026-12-14T12:00:00Z".parse::<jiff::Timestamp>().unwrap().as_second();
        let feed = include_str!("../../../../../Core/openarc-core/tests/fixtures/calendar-overlap.ics");
        let events = calendar_events(feed.into(), now - 3600, now + 3600, Some("UTC".into())).unwrap();
        let mut session = Session::new(None);
        let pin = session.open_pinned_tab_last("https://calendar.google.com/");
        let favorite = session.open_tab("https://calendar.notion.so/");
        let grid = CoreSidebarContainer { section: CoreSidebarSection::App, space_id: None, folder_id: None };
        assert!(session.drop_tab_into(&favorite, grid, None));
        let visible = |session: &Session, id: &str| in_selected_space(session, session.tab(id).unwrap());
        for id in [&pin, &favorite] {
            assert!(visible(&session, id));
            let row = calendar_next(events.clone(), now).unwrap();
            assert!(row.joinable);
            assert_eq!(caption(&row, short_time), "in 4 min");
            assert_eq!(row.event.title, "B");
            assert_eq!(Some(row.event), calendar_join_target(events.clone(), now));
        }
        let other = session.create_space("Other", None, None).unwrap();
        assert!(!visible(&session, &pin));
        assert!(visible(&session, &favorite));
        assert!(session.set_space_profile(&other, "Profile 2"));
        assert!(!visible(&session, &favorite));
        let local = session.open_pinned_tab_last("https://calendar.google.com/");
        assert!(visible(&session, &local));
    }

    #[test]
    fn the_caption_says_now_minutes_or_the_time() {
        let next = |ongoing, minutes_until, start| CoreCalendarNext {
            event: event("Standup", start, start + 900, None),
            ongoing,
            minutes_until,
            joinable: false,
        };
        let time = |seconds: i64| format!("T{seconds}");
        assert_eq!(caption(&next(true, 0, 100), time), "Now");
        assert_eq!(caption(&next(false, 12, 100), time), "in 12 min");
        assert_eq!(caption(&next(false, 90, 100), time), "T100");
        assert_eq!(reminder_body(3), "Starts in 3 min");
        assert_eq!(reminder_body(0), "Starting now");
        assert_eq!(meeting_title(&event(" ", 0, 1, None)), "Meeting");
    }

    #[test]
    fn the_hover_list_shows_meetings_to_come_or_why_there_are_none() {
        let time = |seconds: i64| format!("T{seconds}");
        let titles =
            |items: Vec<PreviewItem>| items.into_iter().map(|item| (item.title, item.opens)).collect::<Vec<_>>();
        assert_eq!(
            titles(preview_items("t", "https://calendar.google.com/", false, None, 0, time)),
            [("Add your calendar's address to see meetings…".to_owned(), PreviewOpen::CalendarFeedPrompt)]
        );
        assert_eq!(titles(preview_items("t", "h", true, None, 0, time))[0].0, "Checking your calendar…");
        assert_eq!(
            titles(preview_items("t", "h", true, Some(&CalendarState::Failed), 0, time))[0].0,
            "Couldn't read the calendar address"
        );
        let mut all_day = event("Holiday", 0, 86400, None);
        all_day.all_day = true;
        let events = CalendarState::Events(vec![
            all_day,
            event("Ended", 0, 50, None),
            event("Review", 90, 200, Some("https://meet.google.com/abc-defg-hij")),
            event("Lunch", 300, 400, None),
        ]);
        assert_eq!(
            titles(preview_items("t", "h", true, Some(&events), 100, time)),
            [
                ("Now  Review".to_owned(), PreviewOpen::NewTab("https://meet.google.com/abc-defg-hij".to_owned())),
                ("T300  Lunch".to_owned(), PreviewOpen::Tab),
            ]
        );
        assert_eq!(titles(preview_items("t", "h", true, Some(&events), 500, time))[0].0, "No more meetings today");
    }
}
