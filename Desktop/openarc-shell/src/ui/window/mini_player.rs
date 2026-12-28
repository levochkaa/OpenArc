//! The mini players above the footer's dock, as the AppKit interface's `BrowserMiniPlayerNSView` and its stack draw
//! them: for media playing in a tab off screen, the tab's icon (back to the tab), previous track, play or pause, next
//! track and mute; a call's player has its microphone and camera in place of the tracks. On hover a player grows
//! upward by a row with the title and Close (and Picture in Picture for a video); a long press on the speaker opens a
//! volume row under the controls. Players come and go at once, newest nearest the dock, and the list above keeps room
//! for their collapsed rows: a player growing on hover covers the list's bottom instead of moving it.

use std::{collections::HashMap, time::Duration};

use gpui::{
    AnyElement, Bounds, Context, MouseButton, Pixels, Role, SharedString, Task, Window, canvas, div, prelude::*, px,
    svg,
};

use super::BrowserWindow;
use crate::clock::Instant;
use crate::ui::settings::ts;
use crate::{
    engine::MediaAction,
    media::{MediaTabs, MiniPlayerItem},
    session::{Session, TabId},
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button_hovered},
        favicons,
        motion::{Animated, Curve},
        symbols::{Weight, symbol},
        theme::{self, Theme},
        tooltip::{self, Placement, TooltipContent},
    },
};

/// `sidebarMiniPlayerHeight`, `sidebarMiniPlayerExpandedHeight`, `sidebarMiniPlayerButtonSize`,
/// `sidebarMiniPlayerInset`, `sidebarMiniPlayerSpacing`.
const HEIGHT: f32 = 32.;
const EXPANDED_HEIGHT: f32 = 66.;
const BUTTON_SIZE: f32 = 24.;
const INSET: f32 = 10.;
const SPACING: f32 = 6.;
const VOLUME_ROW_HEIGHT: f32 = 32.;
const VOLUME_INSET: f32 = 8.;
const CORNER_RADIUS: f32 = 8.;
/// A press on the speaker this long opens the volume row instead of muting.
const LONG_PRESS: Duration = Duration::from_millis(500);
/// The title scrolls 30 pt a second and rests 1.5 s at each end.
const MARQUEE_SPEED: f32 = 30.;
const MARQUEE_REST: f32 = 1.5;
/// Growing on hover and shrinking back (`miniPlayerGrow`, `miniPlayerShrink`).
const GROW: Curve = Curve::EaseInOut(0.2);
const SHRINK: Curve = Curve::EaseOut(0.17);

/// What a player's control does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlayerAction {
    BackToTab,
    PreviousTrack,
    PlayPause,
    NextTrack,
    ToggleMute,
    Close,
    BackToPictureInPicture,
    ToggleMicrophone,
    ToggleCamera,
}

/// One player's motion, by its tab.
struct PlayerMotion {
    expanded: bool,
    /// How far it has grown, from 0 to 1.
    expansion: Animated,
    shows_volume: bool,
    /// How far the volume row has opened, from 0 to 1.
    volume_row: Animated,
    /// When the title started scrolling, while the player is open.
    marquee_since: Option<Instant>,
    /// A press on the speaker waiting to turn long, and whether it did.
    hold: Option<Task<()>>,
    long_pressed: bool,
}

impl Default for PlayerMotion {
    fn default() -> Self {
        Self {
            expanded: false,
            expansion: Animated::new(0.),
            shows_volume: false,
            volume_row: Animated::new(0.),
            marquee_since: None,
            hold: None,
            long_pressed: false,
        }
    }
}

impl PlayerMotion {
    fn height(&self) -> f32 {
        HEIGHT + (EXPANDED_HEIGHT - HEIGHT) * self.expansion.value() + VOLUME_ROW_HEIGHT * self.volume_row.value()
    }

    fn is_running(&self) -> bool {
        self.expansion.is_running() || self.volume_row.is_running()
    }
}

/// The window's players.
#[derive(Default)]
pub(super) struct MiniPlayers {
    motion: HashMap<String, PlayerMotion>,
    /// The tab whose volume slider is held.
    sliding: Option<String>,
}

/// The tabs as the players see them.
struct WindowTabs<'a> {
    session: &'a Session,
    muted: &'a std::collections::HashSet<TabId>,
}

impl MediaTabs for WindowTabs<'_> {
    fn exists(&self, tab: &str) -> bool {
        self.session.tab(tab).is_some()
    }

    fn title_and_url(&self, tab: &str) -> Option<(String, String)> {
        self.session.tab(tab).map(|tab| (tab.display_title(), tab.url().to_owned()))
    }

    fn muted(&self, tab: &str) -> bool {
        self.muted.contains(tab)
    }
}

/// How far a title longer than its row scrolls to show its end, or 0.
fn marquee_distance(title_width: f32, row_width: f32) -> f32 {
    (title_width - row_width).ceil().max(0.)
}

/// Where the scrolling title stands `elapsed` seconds in: at rest, out to its end, at rest, and back.
fn marquee_offset(distance: f32, elapsed: f32) -> f32 {
    let travel = distance / MARQUEE_SPEED;
    let total = MARQUEE_REST * 2. + travel * 2.;
    let time = elapsed % total;
    if time < MARQUEE_REST {
        0.
    } else if time < MARQUEE_REST + travel {
        -distance * (time - MARQUEE_REST) / travel
    } else if time < MARQUEE_REST * 2. + travel {
        -distance
    } else {
        -distance * (1. - (time - MARQUEE_REST * 2. - travel) / travel)
    }
}

/// The player's fill: the sidebar material over the window's background, as AppKit's `NSVisualEffectView`
/// (`.sidebar`, within the window) shows it there: white at 0.133 over the dark window, an even 221 gray in the
/// app's light appearance.
fn fill(theme: &Theme) -> gpui::Rgba {
    if theme.dark {
        gpui::Rgba { r: 1., g: 1., b: 1., a: 0.133 }
    } else {
        gpui::Rgba { r: 221. / 255., g: 221. / 255., b: 221. / 255., a: 1. }
    }
}

/// The 1 pt line around a player: the label color at 0.08.
fn outline(theme: &Theme) -> gpui::Rgba {
    if theme.dark { gpui::Rgba { r: 1., g: 1., b: 1., a: 0.08 } } else { gpui::Rgba { r: 0., g: 0., b: 0., a: 0.08 } }
}

fn player_style(theme: &Theme) -> ButtonStyle {
    ButtonStyle {
        size: px(BUTTON_SIZE),
        corner_radius: px(6.),
        symbol_size: 13.,
        symbol_weight: Weight::Semibold,
        foreground: theme.primary_text,
        hover_background: theme.row_hover,
        pressed_scale: theme::CLOSE_BUTTON_PRESSED_SCALE,
        // AppKit's button cell draws a disabled symbol at half its tint again.
        disabled_foreground: Some(gpui::Rgba {
            a: theme.button_disabled_foreground.a / 2.,
            ..theme.button_disabled_foreground
        }),
        ..ButtonStyle::sidebar_close(theme)
    }
}

fn plain_player_style(theme: &Theme) -> ButtonStyle {
    ButtonStyle { pressed_background: None, pressed_foreground: None, ..player_style(theme) }
}

impl BrowserWindow {
    /// The tabs on screen: the shown one and the other panes of its Split View.
    pub(super) fn visible_tab_ids(&self) -> Vec<String> {
        let Some(shown) = self.session.shown_tab() else { return Vec::new() };
        let shown = shown.id().to_owned();
        let mut visible = self.session.shown_split_panes(&shown);
        if !visible.contains(&shown) {
            visible.push(shown);
        }
        visible
    }

    /// What the players show now, newest first.
    pub(super) fn mini_player_items(&self) -> Vec<MiniPlayerItem> {
        let tabs = WindowTabs { session: &self.session, muted: &self.muted };
        self.tab_media.items(&self.visible_tab_ids(), &tabs)
    }

    /// Room the list leaves for the players' collapsed rows, and the space above the dock under them; 0 without any.
    pub(super) fn mini_players_reserved(items: &[MiniPlayerItem]) -> Pixels {
        if items.is_empty() {
            return px(0.);
        }
        px(items.len() as f32 * HEIGHT + (items.len() - 1) as f32 * SPACING) + theme::SIDEBAR_SECTION_SPACING / 2.
    }

    /// The players, their bottom `bottom` above the element they are placed in, `width` wide.
    pub(super) fn render_mini_players(
        &mut self,
        items: Vec<MiniPlayerItem>,
        width: Pixels,
        opacity: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Players whose tabs are gone forget their motion.
        self.mini_players.motion.retain(|tab, _| items.iter().any(|item| item.tab_id == *tab));
        if items.is_empty() {
            return None;
        }
        // The rail's player keeps its one button: it does not open over it.
        let rail = self.sidebar_rail();
        if rail {
            for motion in self.mini_players.motion.values_mut() {
                motion.expanded = false;
                motion.shows_volume = false;
                motion.expansion.jump(0.);
                motion.volume_row.jump(0.);
            }
        }
        let mut stack =
            div().absolute().left(self.sidebar_column_left()).bottom(theme::SIDEBAR_SECTION_SPACING / 2.).w(width);
        let mut bottom = 0.;
        let mut running = false;
        // Newest nearest the dock.
        for item in items {
            let motion = self.mini_players.motion.entry(item.tab_id.clone()).or_default();
            let height = motion.height();
            running |= motion.is_running();
            let player = self.render_mini_player(item, width, height, theme, window, cx);
            stack = stack.child(div().absolute().left(px(0.)).bottom(px(bottom)).w(width).h(px(height)).child(player));
            bottom += height + SPACING;
        }
        if running {
            window.request_animation_frame();
        }
        Some(stack.h(px(bottom - SPACING)).opacity(opacity).into_any_element())
    }

    #[allow(clippy::too_many_arguments)]
    fn render_mini_player(
        &mut self,
        item: MiniPlayerItem,
        width: Pixels,
        height: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = item.tab_id.clone();
        let (expansion, volume_row, expanded) = {
            let motion = &self.mini_players.motion[&tab];
            (motion.expansion.value(), motion.volume_row.value(), motion.expanded)
        };
        let width_points = f32::from(width);
        let size = px(BUTTON_SIZE);
        let volume_height = VOLUME_ROW_HEIGHT * volume_row;
        let controls_y = height - volume_height - (HEIGHT + BUTTON_SIZE) / 2.;
        let style = plain_player_style(theme);
        let button = |this: &mut Self,
                      name: &str,
                      symbol_name: &str,
                      title: &str,
                      action: PlayerAction,
                      effect: PressEffect,
                      style: ButtonStyle,
                      enabled: bool,
                      window: &mut Window,
                      cx: &mut Context<Self>| {
            let id: SharedString = format!("browser.mini-player.{name}.{}", item.tab_id).into();
            let tip = this.button_tooltip(
                id.clone(),
                TooltipContent::new(title.to_owned()).placed(Placement::AboveCapsule),
                cx,
            );
            let tab = item.tab_id.clone();
            chrome_button_hovered(id.clone(), symbol_name, style, effect, enabled, theme, window, cx, tip)
                .child(tooltip::anchor(&this.tooltips.anchors, id))
                .role(Role::Button)
                .accessibility_id(format!("browser.mini-player.{name}"))
                .aria_label(title.to_owned())
                .on_click(cx.listener(move |this, _, window, cx| {
                    tooltip::dismiss(this, cx);
                    this.mini_player_action(&tab, action, window, cx);
                }))
        };

        let rail = self.sidebar_rail();
        // A call's player has its microphone and camera in place of the tracks.
        let mut controls: Vec<AnyElement> = vec![self.render_mini_player_tab_button(&item, theme, window, cx)];
        match item.call {
            None => {
                let (play_symbol, play_title) = if item.playing {
                    ("pause.fill", ts("browser.mini_player.pause"))
                } else {
                    ("play.fill", ts("browser.mini_player.play"))
                };
                controls.push(
                    button(
                        self,
                        "previous",
                        "backward.end.fill",
                        ts("browser.mini_player.previous_track"),
                        PlayerAction::PreviousTrack,
                        PressEffect::Left,
                        style,
                        item.has_previous_track,
                        window,
                        cx,
                    )
                    .into_any_element(),
                );
                controls.push(
                    button(
                        self,
                        "play-pause",
                        play_symbol,
                        play_title,
                        PlayerAction::PlayPause,
                        PressEffect::Compress,
                        style,
                        true,
                        window,
                        cx,
                    )
                    .into_any_element(),
                );
                controls.push(
                    button(
                        self,
                        "next",
                        "forward.end.fill",
                        ts("browser.mini_player.next_track"),
                        PlayerAction::NextTrack,
                        PressEffect::Right,
                        style,
                        item.has_next_track,
                        window,
                        cx,
                    )
                    .into_any_element(),
                );
            }
            Some(call) => {
                controls.push(
                    button(
                        self,
                        "microphone",
                        if call.microphone_on { "mic.fill" } else { "mic.slash.fill" },
                        if call.microphone_on {
                            ts("browser.mini_player.mute_microphone")
                        } else {
                            ts("browser.mini_player.unmute_microphone")
                        },
                        PlayerAction::ToggleMicrophone,
                        PressEffect::Compress,
                        style,
                        call.can_toggle_microphone,
                        window,
                        cx,
                    )
                    .into_any_element(),
                );
                controls.push(
                    button(
                        self,
                        "camera",
                        if call.camera_on { "video.fill" } else { "video.slash.fill" },
                        if call.camera_on {
                            ts("browser.mini_player.turn_off_camera")
                        } else {
                            ts("browser.mini_player.turn_on_camera")
                        },
                        PlayerAction::ToggleCamera,
                        PressEffect::Compress,
                        style,
                        call.can_toggle_camera,
                        window,
                        cx,
                    )
                    .into_any_element(),
                );
            }
        }
        // The speaker mutes on a click and opens the volume row on a long press.
        let mute = {
            let hold_tab = tab.clone();
            let release_tab = tab.clone();
            button(
                self,
                "mute",
                if item.muted { "speaker.slash.fill" } else { "speaker.wave.2.fill" },
                if item.muted { ts("browser.tab.unmute_action") } else { ts("browser.tab.mute_action") },
                PlayerAction::ToggleMute,
                PressEffect::Compress,
                style,
                true,
                window,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    let tab = hold_tab.clone();
                    let task = cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(LONG_PRESS).await;
                        this.update(cx, |this, cx| {
                            let Some(motion) = this.mini_players.motion.get_mut(&tab) else { return };
                            motion.long_pressed = true;
                            motion.hold = None;
                            // The pointer left the player while the button was held: the player closed, and the
                            // volume row stays shut rather than open under a player nobody points at.
                            if !motion.expanded {
                                return;
                            }
                            let shows = motion.shows_volume;
                            this.set_mini_player_volume_shown(&tab, !shows, cx);
                        })
                        .ok();
                    });
                    if let Some(motion) = this.mini_players.motion.get_mut(&hold_tab) {
                        motion.long_pressed = false;
                        motion.hold = Some(task);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| {
                    if let Some(motion) = this.mini_players.motion.get_mut(&release_tab) {
                        motion.hold = None;
                    }
                }),
            )
        };
        controls.push(mute.into_any_element());

        let mut inset = INSET;
        if rail {
            // The rail has room for Play, or the call's microphone, and on the Mac for the tab's icon before it.
            let main = if item.call.is_some() { 1 } else { 2 };
            let with_tab = width_points >= BUTTON_SIZE * 2. + 4.;
            let mut kept: Vec<AnyElement> = controls
                .into_iter()
                .enumerate()
                .filter(|(at, _)| *at == main || (*at == 0 && with_tab))
                .map(|(_, control)| control)
                .collect();
            kept.truncate(2);
            inset = (width_points - BUTTON_SIZE * kept.len() as f32) / 2.;
            controls = kept;
        }
        let step = (width_points - inset * 2. - BUTTON_SIZE).max(0.) / (controls.len() - 1).max(1) as f32;
        let mut player = div()
            .id(SharedString::from(format!("browser.mini-player.{tab}")))
            .role(Role::Group)
            .accessibility_id(format!("browser.mini-player.{tab}"))
            .aria_label(item.title.clone())
            .relative()
            .size_full()
            .rounded(px(CORNER_RADIUS))
            .overflow_hidden()
            .bg(fill(theme))
            .child(div().absolute().size_full().rounded(px(CORNER_RADIUS)).border_1().border_color(outline(theme)));
        for (index, control) in controls.into_iter().enumerate() {
            player = player.child(
                div().absolute().left(px(inset + index as f32 * step)).top(px(controls_y)).size(size).child(control),
            );
        }

        // The title row over the controls while the player is open: the title, then Picture in Picture for a video,
        // then Close.
        if expansion > 0. {
            let title_row_y = (HEIGHT - BUTTON_SIZE) / 2.;
            let close_x = width_points - INSET - BUTTON_SIZE;
            let pip_x = close_x - BUTTON_SIZE - 2.;
            let title_end = if item.video { pip_x } else { close_x };
            let row_width = (title_end - INSET - 8.).max(0.);
            let title: SharedString = item.title.clone().into();
            let title_width = text_width(&title, window);
            // While the player is open, a long title scrolls to its end and back, resting at both ends.
            let distance = marquee_distance(title_width, row_width - 4.);
            let motion = self.mini_players.motion.get_mut(&tab);
            let offset = match motion {
                Some(motion) if expanded && distance > 0. && !crate::ui::motion::reduce_motion() => {
                    let since = *motion.marquee_since.get_or_insert_with(Instant::now);
                    window.request_animation_frame();
                    marquee_offset(distance, since.elapsed().as_secs_f32())
                }
                Some(motion) => {
                    motion.marquee_since = None;
                    0.
                }
                None => 0.,
            };
            player = player.child(
                div()
                    .absolute()
                    .left(px(INSET + 4.))
                    .top(px(title_row_y + (BUTTON_SIZE - 16.) / 2.))
                    .w(px(row_width))
                    .h(px(16.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .opacity(expansion)
                    .child(
                        div()
                            .absolute()
                            .left(px(2. + offset))
                            .top(px(0.))
                            .h(px(16.))
                            .flex()
                            .items_center()
                            .whitespace_nowrap()
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.primary_text)
                            .child(title),
                    ),
            );
            let close_style = ButtonStyle::sidebar_close(theme);
            let close = button(
                self,
                "close",
                "drawn.xmark",
                ts("browser.mini_player.close"),
                PlayerAction::Close,
                PressEffect::None,
                close_style,
                true,
                window,
                cx,
            );
            player = player.child(
                div().absolute().left(px(close_x)).top(px(title_row_y)).size(size).opacity(expansion).child(close),
            );
            if item.video {
                let pip = button(
                    self,
                    "picture-in-picture",
                    "pip.enter",
                    ts("browser.mini_player.back_to_picture_in_picture"),
                    PlayerAction::BackToPictureInPicture,
                    PressEffect::None,
                    close_style,
                    true,
                    window,
                    cx,
                );
                player = player.child(
                    div().absolute().left(px(pip_x)).top(px(title_row_y)).size(size).opacity(expansion).child(pip),
                );
            }
        }

        // The volume row under the controls.
        if volume_row > 0. {
            player = player.child(self.render_mini_player_volume(&item, width_points, height, volume_row, theme, cx));
        }

        let hover_tab = tab.clone();
        player
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                // As AppKit's tracking area does, only the key window grows its player.
                if *hovered && (rail || !crate::agent::shows_hover(window)) {
                    return;
                }
                // A drag on the slider keeps the row open until it ends.
                if !*hovered && this.mini_players.sliding.as_deref() == Some(hover_tab.as_str()) {
                    return;
                }
                if !*hovered {
                    this.set_mini_player_volume_shown(&hover_tab, false, cx);
                }
                this.set_mini_player_expanded(&hover_tab, *hovered, cx);
            }))
            .into_any_element()
    }

    /// The tab's icon, which shows the tab: its site icon, or a globe.
    fn render_mini_player_tab_button(
        &mut self,
        item: &MiniPlayerItem,
        theme: &Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id: SharedString = format!("browser.mini-player.tab.{}", item.tab_id).into();
        let hovered = window_hovered(&self.hovered_row, &id);
        let icon = match favicons::icon(&item.url) {
            Some(image) => gpui::img(image).size_full().into_any_element(),
            None => {
                let globe = symbol("globe", 13., Weight::Regular);
                svg().path(globe.path).size_full().text_color(theme.secondary_text).into_any_element()
            }
        };
        let tip = TooltipContent::new(ts("browser.mini_player.back_to_tab")).placed(Placement::AboveCapsule);
        let hover_id = id.clone();
        let tab = item.tab_id.clone();
        div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id("browser.mini-player.tab")
            .aria_label(crate::ui::settings::strings::t("browser.picture_in_picture.back_to_tab"))
            .relative()
            .size(px(BUTTON_SIZE))
            .rounded(px(6.))
            .when(hovered, |button| button.bg(theme.row_hover))
            .child(div().absolute().left(px(4.)).top(px(4.)).size(px(16.)).child(icon))
            .child(tooltip::anchor(&self.tooltips.anchors, id))
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                let active = *hovered && crate::agent::shows_hover(window);
                if active {
                    this.hovered_row = Some(hover_id.to_string());
                } else if this.hovered_row.as_deref() == Some(hover_id.as_ref()) {
                    this.hovered_row = None;
                }
                // The listener already updates the window: the tooltip goes through it, not through
                // `button_tooltip`'s handler, whose second update of the window would panic.
                tooltip::hover(
                    this,
                    hover_id.clone(),
                    tooltip::TooltipTarget::Button,
                    tip.clone(),
                    *hovered,
                    window,
                    cx,
                );
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                tooltip::dismiss(this, cx);
                this.mini_player_action(&tab, PlayerAction::BackToTab, window, cx);
            }))
            .into_any_element()
    }

    /// The volume slider, from silent to full, filled in the text color: a regular `NSSlider` as macOS draws it, a
    /// 6 pt track and a 20 by 16 pt capsule knob, light gray in the dark appearance.
    #[allow(clippy::too_many_arguments)]
    fn render_mini_player_volume(
        &mut self,
        item: &MiniPlayerItem,
        width: f32,
        height: f32,
        progress: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const SLIDER_HEIGHT: f32 = 20.;
        const TRACK: f32 = 6.;
        const KNOB: f32 = 20.;
        const KNOB_HEIGHT: f32 = 16.;
        let slider_width = width - VOLUME_INSET * 2.;
        let top = height - VOLUME_ROW_HEIGHT * progress + ((VOLUME_ROW_HEIGHT - SLIDER_HEIGHT) / 2.).round();
        let volume = item.volume.clamp(0., 1.) as f32;
        let knob_x = (slider_width - KNOB) * volume;
        let browser = cx.entity().downgrade();
        let tab = item.tab_id.clone();
        let track_rest = gpui::Rgba { a: theme.row_hover.a * 2., ..theme.row_hover };
        div()
            .id(SharedString::from(format!("browser.mini-player.volume.{tab}")))
            .role(Role::Slider)
            .accessibility_id("browser.mini-player.volume")
            .aria_label(crate::ui::settings::strings::t("browser.mini_player.volume"))
            .absolute()
            .left(px(VOLUME_INSET))
            .top(px(top))
            .w(px(slider_width))
            .h(px(SLIDER_HEIGHT))
            .opacity(progress)
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px((SLIDER_HEIGHT - TRACK) / 2.))
                    .w(px(slider_width))
                    .h(px(TRACK))
                    .rounded(px(TRACK / 2.))
                    .bg(track_rest),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px((SLIDER_HEIGHT - TRACK) / 2.))
                    .w(px(knob_x + KNOB / 2.))
                    .h(px(TRACK))
                    .rounded(px(TRACK / 2.))
                    // The fill the slider draws in the text color comes out a little brighter in the dark, and darker in
                    // the light.
                    .bg(if theme.dark {
                        gpui::hsla(0., 0., 251. / 255., 1.)
                    } else {
                        gpui::hsla(0., 0., 8. / 255., 1.)
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(knob_x))
                    .top(px((SLIDER_HEIGHT - KNOB_HEIGHT) / 2.))
                    .w(px(KNOB))
                    .h(px(KNOB_HEIGHT))
                    .rounded_full()
                    .bg(if theme.dark { gpui::hsla(0., 0., 222. / 255., 1.) } else { gpui::white() })
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.3),
                        offset: gpui::point(px(0.), px(0.5)),
                        blur_radius: px(1.),
                        spread_radius: px(0.),
                        inset: false,
                    }]),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |area: Bounds<Pixels>, _, window, _| {
                        let value_at = move |x: Pixels| {
                            let travel = f32::from(area.size.width) - KNOB;
                            ((f32::from(x - area.origin.x) - KNOB / 2.) / travel.max(1.)).clamp(0., 1.) as f64
                        };
                        let down_browser = browser.clone();
                        let down_tab = tab.clone();
                        let down_value = value_at;
                        window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Bubble
                                || event.button != MouseButton::Left
                                || !area.contains(&event.position)
                            {
                                return;
                            }
                            let volume = down_value(event.position.x);
                            down_browser
                                .update(cx, |this, cx| {
                                    this.mini_players.sliding = Some(down_tab.clone());
                                    this.set_mini_player_volume(&down_tab, volume, cx);
                                })
                                .ok();
                        });
                        let move_browser = browser.clone();
                        let move_tab = tab.clone();
                        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Bubble || event.pressed_button != Some(MouseButton::Left) {
                                return;
                            }
                            let volume = value_at(event.position.x);
                            move_browser
                                .update(cx, |this, cx| {
                                    if this.mini_players.sliding.as_deref() == Some(move_tab.as_str()) {
                                        this.set_mini_player_volume(&move_tab, volume, cx);
                                    }
                                })
                                .ok();
                        });
                        let up_browser = browser.clone();
                        let up_tab = tab.clone();
                        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Bubble || event.button != MouseButton::Left {
                                return;
                            }
                            up_browser
                                .update(cx, |this, cx| {
                                    if this.mini_players.sliding.as_deref() != Some(up_tab.as_str()) {
                                        return;
                                    }
                                    this.mini_players.sliding = None;
                                    // The drag may have left the player on the way: it closes then.
                                    if !this.mini_player_bounds_contain(&up_tab, event.position) {
                                        this.set_mini_player_volume_shown(&up_tab, false, cx);
                                        this.set_mini_player_expanded(&up_tab, false, cx);
                                    }
                                })
                                .ok();
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }

    /// Whether `point` lies in the player of `tab`, as its slider's last layout placed it.
    fn mini_player_bounds_contain(&self, tab: &str, point: gpui::Point<Pixels>) -> bool {
        let anchors = self.tooltips.anchors.borrow();
        let id: SharedString = format!("browser.mini-player.tab.{tab}").into();
        // The tab button sits in the player's controls row: the player spans the sidebar's width around it, from
        // its title row above to the volume row below.
        anchors.get(&id).is_some_and(|button| {
            let width = self.sidebar_column_width();
            let left = button.origin.x - px(INSET);
            let top = button.origin.y - px(EXPANDED_HEIGHT - HEIGHT + (HEIGHT - BUTTON_SIZE) / 2.);
            let bottom = button.origin.y + px(BUTTON_SIZE + (HEIGHT - BUTTON_SIZE) / 2. + VOLUME_ROW_HEIGHT);
            point.x >= left && point.x <= left + width && point.y >= top && point.y <= bottom
        })
    }

    pub(super) fn set_mini_player_expanded(&mut self, tab: &str, expanded: bool, cx: &mut Context<Self>) {
        let Some(motion) = self.mini_players.motion.get_mut(tab) else { return };
        if motion.expanded == expanded {
            return;
        }
        motion.expanded = expanded;
        motion.expansion.set(if expanded { 1. } else { 0. }, if expanded { GROW } else { SHRINK });
        cx.notify();
    }

    fn set_mini_player_volume_shown(&mut self, tab: &str, shows: bool, cx: &mut Context<Self>) {
        let Some(motion) = self.mini_players.motion.get_mut(tab) else { return };
        if motion.shows_volume == shows {
            return;
        }
        motion.shows_volume = shows;
        motion.volume_row.set(if shows { 1. } else { 0. }, if shows { GROW } else { SHRINK });
        cx.notify();
    }

    fn set_mini_player_volume(&mut self, tab: &str, volume: f64, cx: &mut Context<Self>) {
        self.tab_media.set_volume(tab, volume);
        if let Some(live) = self.pages.get(tab) {
            self.engine.set_media_volume(live.page, volume);
        }
        cx.notify();
    }

    /// What a player's control does, as the AppKit sidebar's `miniPlayers.onAction`.
    pub(super) fn mini_player_action(
        &mut self,
        tab: &str,
        action: PlayerAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PlayerAction::BackToTab => self.select_tab(tab, window, cx),
            PlayerAction::PreviousTrack => self.control_media(tab, MediaAction::PreviousTrack),
            PlayerAction::NextTrack => self.control_media(tab, MediaAction::NextTrack),
            PlayerAction::PlayPause => {
                let playing = self.tab_media.state(tab).is_some_and(|state| state.playing);
                self.control_media(tab, if playing { MediaAction::Pause } else { MediaAction::Play });
            }
            PlayerAction::ToggleMute => {
                // A long press opened the volume row instead.
                let long = self.mini_players.motion.get_mut(tab).is_some_and(|motion| {
                    motion.hold = None;
                    std::mem::take(&mut motion.long_pressed)
                });
                if !long {
                    let muted = self.muted.contains(tab);
                    self.set_tab_muted(tab, !muted, cx);
                }
            }
            PlayerAction::Close => self.tab_media.dismiss(tab),
            PlayerAction::BackToPictureInPicture => self.return_to_picture_in_picture(tab, cx),
            PlayerAction::ToggleMicrophone => self.control_media(tab, MediaAction::ToggleMicrophone),
            PlayerAction::ToggleCamera => self.control_media(tab, MediaAction::ToggleCamera),
        }
        cx.notify();
    }

    fn control_media(&mut self, tab: &str, action: MediaAction) {
        if !self.tab_media.can_control(tab, action) {
            return;
        }
        if let Some(live) = self.pages.get(tab) {
            self.engine.control_media(live.page, action);
        }
    }

    /// The player's Picture in Picture button: the video plays again in the floating window. The engine asks only a
    /// playing video, so the request waits for play to start; a page that does not go keeps its player.
    fn return_to_picture_in_picture(&mut self, tab: &str, cx: &mut Context<Self>) {
        if !self.tab_media.return_to_picture_in_picture(tab, &self.visible_tab_ids()) {
            return;
        }
        if !self.tab_media.state(tab).is_some_and(|state| state.playing) {
            self.control_media(tab, MediaAction::Play);
        }
        let tab = tab.to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            this.update(cx, |this, _| {
                if this.tab_media.asked_picture_in_picture(&tab)
                    && let Some(live) = this.pages.get(&tab)
                {
                    this.engine.set_picture_in_picture(live.page, true);
                }
            })
            .ok();
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            this.update(cx, |this, cx| {
                if this.tab_media.picture_in_picture_refused(&tab) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Picture in Picture on leaving a tab: a playing video follows the person out of its tab and returns when they
    /// come back. Panes that stay on screen in a split and closed tabs are left alone.
    pub(super) fn update_picture_in_picture(&mut self, leaving: Option<String>, cx: &mut Context<Self>) {
        let entering = self.session.shown_tab().map(|tab| tab.id().to_owned());
        let visible = self.visible_tab_ids();
        let staying = leaving.as_ref().is_none_or(|tab| visible.contains(tab) || self.session.tab(tab).is_none())
            || !openarc_native::defaults_bool("browser.settings.pictureInPictureEnabled", true);
        let (ask, take_out) =
            self.tab_media.picture_in_picture_on_switch(leaving.as_deref(), entering.as_deref(), staying);
        if take_out && let Some(live) = entering.as_ref().and_then(|tab| self.pages.get(tab)) {
            self.engine.set_picture_in_picture(live.page, false);
        }
        if let Some(leaving) = leaving.filter(|_| ask) {
            self.ask_picture_in_picture(leaving, cx);
        }
    }

    /// Asks the tab's page to put its video in Picture in Picture; a page that does not go keeps its player.
    pub(super) fn ask_picture_in_picture(&mut self, tab: String, cx: &mut Context<Self>) {
        if let Some(live) = self.pages.get(&tab) {
            self.engine.set_picture_in_picture(live.page, true);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            this.update(cx, |this, cx| {
                if this.tab_media.picture_in_picture_refused(&tab) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

fn window_hovered(hovered: &Option<String>, id: &SharedString) -> bool {
    hovered.as_deref() == Some(id.as_ref())
}

/// The width of the title in the player's font.
fn text_width(text: &SharedString, window: &mut Window) -> f32 {
    let font = gpui::Font { weight: gpui::FontWeight::MEDIUM, ..gpui::font(theme::ui_font_family()) };
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(window.text_system().shape_line(text.clone(), px(12.), &[run], None).width).ceil()
}

#[cfg(test)]
mod tests {
    use super::{marquee_distance, marquee_offset};

    #[test]
    fn a_long_title_scrolls_only_past_its_row() {
        assert_eq!(marquee_distance(300., 160.), 140.);
        assert_eq!(marquee_distance(100., 160.), 0.);
    }

    #[test]
    fn the_title_rests_at_both_ends() {
        // 60 pt at 30 pt a second: 2 s each way, 1.5 s at each end.
        assert_eq!(marquee_offset(60., 1.), 0.);
        assert_eq!(marquee_offset(60., 2.5), -30.);
        assert_eq!(marquee_offset(60., 4.), -60.);
        assert_eq!(marquee_offset(60., 6.), -30.);
        assert_eq!(marquee_offset(60., 7.5), 0.);
    }
}
