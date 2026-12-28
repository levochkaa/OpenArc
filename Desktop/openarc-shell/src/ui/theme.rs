//! The chrome's colors and sizes: the AppKit interface's `BrowserChromeColors` value for value (generated from it;
//! keep both in step), and the sizes of `BrowserChromeLayout`.

use gpui::{FontWeight, Pixels, Rgba, SharedString, Window, WindowAppearance, px};

/// The sidebar's default width.
pub const SIDEBAR_WIDTH: Pixels = px(228.);
/// The narrowest and the widest the sidebar gets with titles. On the Mac the window controls and the
/// header's buttons share a line.
pub const SIDEBAR_MIN_WIDTH: Pixels = px(if cfg!(target_os = "macos") { 169. } else { 152. });
pub const SIDEBAR_MAX_WIDTH: Pixels = px(500.);
/// The rail, which shows only icons: on the Mac as wide as the window controls need.
pub const SIDEBAR_RAIL_WIDTH: Pixels = px(if cfg!(target_os = "macos") { 76. } else { 60. });
/// What the rail leaves its rows between the sidebar's paddings.
pub const SIDEBAR_RAIL_ROW_WIDTH: Pixels = px(if cfg!(target_os = "macos") { 60. } else { 44. });
/// Below this a drag of the edge hides the sidebar.
pub const SIDEBAR_COLLAPSE_DRAG_WIDTH: Pixels = px(40.);
/// The edge snaps to the default width within this distance.
pub const SIDEBAR_SNAP_THRESHOLD: Pixels = px(14.);
pub const SIDEBAR_OUTER_PADDING: Pixels = px(8.);
pub const SIDEBAR_SECTION_SPACING: Pixels = px(10.);
/// From the header to the Space title.
pub const SIDEBAR_LIST_TOP_SPACING: Pixels = px(8.);
/// From the Space title to the first row.
pub const SIDEBAR_LIST_END_INSET: Pixels = px(5.);
pub const SIDEBAR_SPACE_TITLE_X: Pixels = px(5.);
pub const ROW_PADDING: Pixels = px(10.);
pub const ROW_TRAILING_PADDING: Pixels = px(8.);
pub const ROW_CONTENT_SPACING: Pixels = px(8.);
pub const SPACE_SYMBOL_SIZE: f32 = 14.;

/// A sidebar size the interface theme may set (`BrowserChromeLayout`'s themed sizes), or its default.
fn themed(read: impl Fn(&openarc_core::chrome_theme::CoreChromeTheme) -> Option<f64>, default: f32) -> Pixels {
    px(crate::ui::interface_theme::current().and_then(|theme| read(&theme)).map_or(default, |value| value as f32))
}

/// The interface theme's text scale, 1 without one.
fn font_scale() -> f32 {
    crate::ui::interface_theme::current().map_or(1., |theme| theme.font_scale as f32)
}

/// The gap between the sidebar's rows.
pub fn sidebar_list_spacing() -> Pixels {
    themed(|theme| theme.row_spacing, 5.)
}

pub fn row_height() -> Pixels {
    themed(|theme| theme.row_height, 36.)
}

/// A sidebar row's corners, and the address row's.
pub fn row_radius() -> Pixels {
    themed(|theme| theme.row_radius, 12.)
}

/// A row title's size, times the theme's text scale.
pub fn row_font_size() -> Pixels {
    themed(|theme| theme.row_font_size, 14.) * font_scale()
}

/// Icons center in this leading column, as wide as a row is high, and titles start after it.
pub fn row_leading_column() -> Pixels {
    row_height()
}

/// Where a row's title starts: labels draw their text 2 pt inside their frame.
pub fn row_title_x() -> Pixels {
    row_leading_column() - px(2.)
}

pub fn space_font_size() -> Pixels {
    px(13.) * font_scale()
}

/// Enumerate system and bundled families only if a theme asks for one, once per app.
#[derive(Default)]
pub(super) struct ThemeFonts(std::cell::OnceCell<Vec<String>>);

impl gpui::Global for ThemeFonts {}

impl ThemeFonts {
    fn resolve(&self, family: Option<&str>, read: impl FnOnce() -> Vec<String>) -> Option<SharedString> {
        let family = family?;
        let known = self.0.get_or_init(read);
        known.iter().any(|name| name == family).then(|| family.to_owned().into())
    }
}

/// The interface theme's family for row titles, where the system has it (`BrowserChromeTheme.font`).
pub fn row_font_family(cx: &gpui::App) -> Option<SharedString> {
    let theme = crate::ui::interface_theme::current()?;
    cx.try_global::<ThemeFonts>()?.resolve(theme.font_family.as_deref(), || cx.text_system().all_font_names())
}

/// The symbol to draw for `name` on the chrome's buttons and the sidebar's rows: the interface theme's replacement
/// where it names one the system has (`BrowserChromeTheme.symbol`).
pub fn themed_symbol(name: &str) -> String {
    crate::ui::interface_theme::current()
        .and_then(|theme| theme.icons.iter().find(|icon| icon.name == name).map(|icon| icon.replacement.clone()))
        .filter(|replacement| crate::ui::symbols::exists(replacement))
        .unwrap_or_else(|| name.to_owned())
}

/// Whether the interface theme hides a part of the chrome (`navigationButtons`, `profile`, `spaces`, `library`).
pub fn hides(part: &str) -> bool {
    crate::ui::interface_theme::current().is_some_and(|theme| theme.hidden_parts.iter().any(|hidden| hidden == part))
}
pub const FAVICON_SIZE: Pixels = px(16.);
pub const FOLDER_INDENT: Pixels = px(16.);
pub const ROW_PRESSED_SCALE: f32 = 0.985;
pub const NEW_TAB_SYMBOL_SIZE: f32 = 15.5;
pub const CLOSE_BUTTON_SIZE: Pixels = px(24.);
pub const CLOSE_BUTTON_TRAILING_PADDING: Pixels = px(6.);
pub const CLOSE_BUTTON_PRESSED_SCALE: f32 = 0.92;
pub const DIVIDER_HEIGHT: Pixels = px(12.);
pub const DIVIDER_INSET: Pixels = px(10.);
pub const DIVIDER_THICKNESS: Pixels = px(0.5);
pub const CURRENT_URL_TEXT_LEADING: Pixels = px(11.);
pub const CURRENT_URL_FADE_WIDTH: Pixels = px(16.);
/// Header and dock buttons, 34 pt apart.
pub const SIDEBAR_CHROME_BUTTON_SIZE: Pixels = px(32.);
pub const SIDEBAR_CHROME_BUTTON_SPACING: Pixels = px(2.);
pub const SIDEBAR_CHROME_BUTTON_RADIUS: Pixels = px(6.);
pub const SIDEBAR_CHROME_SYMBOL_SIZE: f32 = 15.5;
/// Lifts the header buttons so their center lines up with the window controls.
pub const SIDEBAR_HEADER_BUTTON_Y: Pixels = px(-0.5);
/// The reload button reaches past the URL field's trailing edge.
pub const SIDEBAR_HEADER_TRAILING_OVERHANG: Pixels = px(2.);
pub const SIDEBAR_WINDOW_CONTROLS_LEADING: Pixels = px(5.);
pub const SIDEBAR_WINDOW_CONTROLS_TOGGLE_GAP: Pixels = px(-2.);
pub const SIDEBAR_DOCK_TOP_INSET: Pixels = px(9.);
pub const SIDEBAR_DOCK_BOTTOM_INSET: Pixels = px(1.);
pub const SIDEBAR_DOCK_ITEM_WIDTH: Pixels = px(34.);
pub const SIDEBAR_DOCK_ITEM_MIN_WIDTH: Pixels = px(28.);
pub const CHROME_BUTTON_SIZE: Pixels = px(28.);
/// The page's inset from the window edges, and its corner radius.
pub const CONTENT_EDGE_INSET: Pixels = px(10.);
pub const CONTENT_RADIUS: Pixels = px(6.);
/// Traffic lights: 14 pt, 9 pt apart, 6 pt before the sidebar toggle.
pub const WINDOW_CONTROL_SIZE: Pixels = px(14.);
pub const WINDOW_CONTROL_SPACING: Pixels = px(9.);
pub const WINDOW_CONTROLS_TRAILING_SPACING: Pixels = px(6.);
pub const COMMAND_BAR_WIDTH: Pixels = px(763.);
pub const FIND_BAR_RADIUS: Pixels = px(5.);

/// The system's red (`NSColor.systemRed`) in light and dark appearances: a certificate error's lock and label.
pub fn system_red(dark: bool) -> Rgba {
    if dark { rgba8(255, 69, 58, 1.) } else { rgba8(255, 59, 48, 1.) }
}

fn rgba8(red: u8, green: u8, blue: u8, alpha: f32) -> Rgba {
    Rgba { r: red as f32 / 255., g: green as f32 / 255., b: blue as f32 / 255., a: alpha }
}

impl Theme {
    /// The colors for the window's appearance, with the picked interface theme's over them.
    pub fn for_window(window: &Window) -> Self {
        Self::for_browser_window(window, false)
    }

    pub fn for_browser_window(window: &Window, incognito: bool) -> Self {
        Self::for_appearance(window.appearance(), incognito, super::interface_theme::current().as_deref())
    }

    /// Incognito draws on dark slate even when the system is light. Resolve the foregrounds and
    /// interface theme overrides for that same appearance before applying the two special fills.
    fn for_appearance(
        appearance: WindowAppearance,
        incognito: bool,
        interface: Option<&openarc_core::chrome_theme::CoreChromeTheme>,
    ) -> Self {
        let dark = incognito || matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark);
        let mut theme = if dark { Self::dark() } else { Self::light() };
        if let Some(interface) = interface {
            theme = theme.with_interface_theme(interface);
        } else {
            // A Space with a custom palette builds its own sidebar from light() or dark().
            theme.standard_sidebar = true;
        }
        if incognito {
            theme.solid_background = theme.incognito_background;
            theme.content_background = theme.incognito_empty_page;
        }
        theme
    }
}

impl Theme {
    /// The selected row and the empty address sit on a tint. Keep custom themes' own roles.
    pub fn new_tab_text(&self, selected: bool) -> Rgba {
        if self.standard_sidebar && selected { self.sidebar_chrome_foreground } else { self.sidebar_dim_text }
    }

    /// On a tinted row the system appearance may have the opposite contrast to the Space.
    pub fn space_input_colors(&self) -> (Rgba, Rgba) {
        (self.sidebar_row_text, Rgba { a: self.primary_text.a, ..self.sidebar_row_text })
    }

    /// Library draws an extra shade behind its search row. Use the palette's neutral ink there.
    pub fn space_library_input_colors(&self) -> (Rgba, Rgba) {
        (Rgba { a: 1., ..self.primary_text }, self.sidebar_chrome_pressed_foreground)
    }

    pub fn address_prompt(&self) -> Rgba {
        if self.standard_sidebar { self.sidebar_chrome_foreground } else { self.command_bar_placeholder }
    }

    /// New Tab uses the same panel with or without a page behind it.
    pub fn command_prompt(&self, new_tab: bool) -> Rgba {
        if self.dark {
            rgba8(255, 255, 255, 0.55)
        } else if new_tab && self.standard_sidebar {
            // Lightest opaque 8-bit gray that retains 4.5:1 contrast on the standard light panel.
            rgba8(113, 113, 113, 1.)
        } else {
            rgba8(0, 0, 0, 0.25)
        }
    }

    /// The field of a color role of `BrowserChromeColors`, by the name an interface theme gives it; none for a
    /// role the shell does not draw.
    fn role_mut(&mut self, role: &str) -> Option<&mut Rgba> {
        Some(match role {
            "solidBackground" => &mut self.solid_background,
            "incognitoBackground" => &mut self.incognito_background,
            "incognitoEmptyPage" => &mut self.incognito_empty_page,
            "commandBarNeutralSelection" => &mut self.command_bar_neutral_selection,
            "internalPageIcon" => &mut self.internal_page_icon,
            "contentBackground" => &mut self.content_background,
            "rowHover" => &mut self.row_hover,
            "rowSelected" => &mut self.row_selected,
            "sidebarRowText" => &mut self.sidebar_row_text,
            "sidebarDimText" => &mut self.sidebar_dim_text,
            "sidebarFolderStroke" => &mut self.sidebar_folder_stroke,
            "sidebarFolderBack" => &mut self.sidebar_folder_back,
            "sidebarFolderFill" => &mut self.sidebar_folder_fill,
            "sidebarChromeForeground" => &mut self.sidebar_chrome_foreground,
            "sidebarChromeDisabledForeground" => &mut self.sidebar_chrome_disabled_foreground,
            "sidebarChromePressedForeground" => &mut self.sidebar_chrome_pressed_foreground,
            "sidebarChromeHover" => &mut self.sidebar_chrome_hover,
            "sidebarChromePressed" => &mut self.sidebar_chrome_pressed,
            "sidebarDockForeground" => &mut self.sidebar_dock_foreground,
            "splitFocusedPaneBorder" => &mut self.split_focused_pane_border,
            "splitFocusedPaneGlow" => &mut self.split_focused_pane_glow,
            "splitChip" => &mut self.split_chip,
            "splitChipFocused" => &mut self.split_chip_focused,
            "currentURLRow" => &mut self.current_url_row,
            "currentURLRowHover" => &mut self.current_url_row_hover,
            "currentURLButtonHover" => &mut self.current_url_button_hover,
            "rowCloseHover" => &mut self.row_close_hover,
            "rowCloseForeground" => &mut self.row_close_foreground,
            "sidebarDivider" => &mut self.sidebar_divider,
            "sidebarOverlayBorder" => &mut self.sidebar_overlay_border,
            "sidebarTopChromeDivider" => &mut self.sidebar_top_chrome_divider,
            "sidebarClearButtonForeground" => &mut self.sidebar_clear_button_foreground,
            "sidebarDropTargetBand" => &mut self.sidebar_drop_target_band,
            "sidebarDropIndicator" => &mut self.sidebar_drop_indicator,
            "primaryText" => &mut self.primary_text,
            "secondaryText" => &mut self.secondary_text,
            "sidebarPinnedSlash" => &mut self.sidebar_pinned_slash,
            "currentURLText" => &mut self.current_url_text,
            "buttonBackground" => &mut self.button_background,
            "buttonHoverBackground" => &mut self.button_hover_background,
            "buttonBorder" => &mut self.button_border,
            "buttonHoverBorder" => &mut self.button_hover_border,
            "buttonDisabledForeground" => &mut self.button_disabled_foreground,
            "chromeButtonHoverBackground" => &mut self.chrome_button_hover_background,
            "chromeButtonPressedBackground" => &mut self.chrome_button_pressed_background,
            "chromeButtonHoverForeground" => &mut self.chrome_button_hover_foreground,
            "chromeButtonPressedForeground" => &mut self.chrome_button_pressed_foreground,
            "chromeButtonHighlightGlow" => &mut self.chrome_button_highlight_glow,
            "resizeHandle" => &mut self.resize_handle,
            "resizeHandleHover" => &mut self.resize_handle_hover,
            "commandBarBackdropTint" => &mut self.command_bar_backdrop_tint,
            "commandBarPanelTint" => &mut self.command_bar_panel_tint,
            "commandBarPanelBorder" => &mut self.command_bar_panel_border,
            "commandBarFieldTint" => &mut self.command_bar_field_tint,
            "commandBarFieldBorder" => &mut self.command_bar_field_border,
            "commandBarPlaceholder" => &mut self.command_bar_placeholder,
            "commandBarCompletion" => &mut self.command_bar_completion,
            "commandBarRowSelectedText" => &mut self.command_bar_row_selected_text,
            "commandBarRowText" => &mut self.command_bar_row_text,
            "commandBarRowDetail" => &mut self.command_bar_row_detail,
            "commandBarRowIcon" => &mut self.command_bar_row_icon,
            "commandBarSuggestionSelected" => &mut self.command_bar_suggestion_selected,
            "incognitoBannerBackground" => &mut self.incognito_banner_background,
            "incognitoBannerBorder" => &mut self.incognito_banner_border,
            "incognitoBannerText" => &mut self.incognito_banner_text,
            "findBarFill" => &mut self.find_bar_fill,
            "findBarText" => &mut self.find_bar_text,
            "findBarPlaceholder" => &mut self.find_bar_placeholder,
            "findBarSymbol" => &mut self.find_bar_symbol,
            "findBarControl" => &mut self.find_bar_control,
            "findBarControlHover" => &mut self.find_bar_control_hover,
            "findBarControlDisabled" => &mut self.find_bar_control_disabled,
            "findBarDivider" => &mut self.find_bar_divider,
            "findBarNotFound" => &mut self.find_bar_not_found,
            "tooltipBackground" => &mut self.tooltip_background,
            "tooltipBorder" => &mut self.tooltip_border,
            "tooltipText" => &mut self.tooltip_text,
            "tooltipCaption" => &mut self.tooltip_caption,
            "tooltipKeyBackground" => &mut self.tooltip_key_background,
            "tooltipKeyBase" => &mut self.tooltip_key_base,
            "tooltipKeyText" => &mut self.tooltip_key_text,
            "librarySectionSelected" => &mut self.library_section_selected,
            "librarySectionText" => &mut self.library_section_text,
            "librarySectionSelectedText" => &mut self.library_section_selected_text,
            "librarySectionSelectedIcon" => &mut self.library_section_selected_icon,
            "librarySectionSelectedIconFill" => &mut self.library_section_selected_icon_fill,
            "libraryRowTitle" => &mut self.library_row_title,
            "libraryRowDetail" => &mut self.library_row_detail,
            "libraryCardFill" => &mut self.library_card_fill,
            "libraryRowHover" => &mut self.library_row_hover,
            "libraryRowTitleHover" => &mut self.library_row_title_hover,
            "libraryRowMore" => &mut self.library_row_more,
            "libraryEaselPanel" => &mut self.library_easel_panel,
            "libraryEaselPanelEdge" => &mut self.library_easel_panel_edge,
            "libraryEaselTitle" => &mut self.library_easel_title,
            "libraryEaselMark" => &mut self.library_easel_mark,
            "librarySpaceChip" => &mut self.library_space_chip,
            "librarySpaceAvatar" => &mut self.library_space_avatar,
            "librarySpaceAvatarFace" => &mut self.library_space_avatar_face,
            "librarySpaceCardControl" => &mut self.library_space_card_control,
            "librarySearchIcon" => &mut self.library_search_icon,
            "librarySearchPrompt" => &mut self.library_search_prompt,
            "librarySectionHover" => &mut self.library_section_hover,
            "libraryColumnLight" => &mut self.library_column_light,
            "libraryColumnEdge" => &mut self.library_column_edge,
            _ => return None,
        })
    }

    /// The colors with an interface theme's over them, for this appearance.
    pub fn with_interface_theme(mut self, theme: &openarc_core::chrome_theme::CoreChromeTheme) -> Self {
        let dark = self.dark;
        for color in theme.colors.iter().filter(|color| color.dark == dark) {
            if let Some(field) = self.role_mut(&color.role) {
                *field =
                    Rgba { r: color.red as f32, g: color.green as f32, b: color.blue as f32, a: color.alpha as f32 };
                if color.role == "commandBarPanelTint" {
                    self.command_bar_surface = *field;
                }
            }
        }
        self
    }
}

/// The chrome's colors for one appearance.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub solid_background: Rgba,
    pub incognito_background: Rgba,
    pub incognito_empty_page: Rgba,
    pub command_bar_neutral_selection: Rgba,
    pub internal_page_icon: Rgba,
    pub content_background: Rgba,
    pub row_hover: Rgba,
    pub row_selected: Rgba,
    pub sidebar_row_text: Rgba,
    pub sidebar_dim_text: Rgba,
    standard_sidebar: bool,
    pub sidebar_folder_stroke: Rgba,
    pub sidebar_folder_back: Rgba,
    pub sidebar_folder_fill: Rgba,
    pub sidebar_chrome_foreground: Rgba,
    pub sidebar_chrome_disabled_foreground: Rgba,
    pub sidebar_chrome_pressed_foreground: Rgba,
    pub sidebar_chrome_hover: Rgba,
    pub sidebar_chrome_pressed: Rgba,
    /// A Space's dock icon while another Space is selected.
    pub sidebar_dock_foreground: Rgba,
    /// The focused Split View pane: a black border inside it and a white glow around it.
    pub split_focused_pane_border: Rgba,
    pub split_focused_pane_glow: Rgba,
    /// Member chips of a Split View row; dark mode fills them with white at 7 %.
    pub split_chip: Rgba,
    pub split_chip_focused: Rgba,
    pub current_url_row: Rgba,
    pub current_url_row_hover: Rgba,
    pub current_url_button_hover: Rgba,
    pub row_close_hover: Rgba,
    pub row_close_foreground: Rgba,
    pub sidebar_divider: Rgba,
    pub sidebar_overlay_border: Rgba,
    pub sidebar_top_chrome_divider: Rgba,
    pub sidebar_clear_button_foreground: Rgba,
    /// Behind a folder that takes a dragged tab, without a Space theme.
    pub sidebar_drop_target_band: Rgba,
    pub sidebar_drop_indicator: Rgba,
    pub primary_text: Rgba,
    pub secondary_text: Rgba,
    /// The slash between a pinned tab's favicon and the page it moved to.
    pub sidebar_pinned_slash: Rgba,
    pub current_url_text: Rgba,
    pub button_background: Rgba,
    pub button_hover_background: Rgba,
    pub button_border: Rgba,
    pub button_hover_border: Rgba,
    pub button_disabled_foreground: Rgba,
    pub chrome_button_hover_background: Rgba,
    pub chrome_button_pressed_background: Rgba,
    pub chrome_button_hover_foreground: Rgba,
    pub chrome_button_pressed_foreground: Rgba,
    pub chrome_button_highlight_glow: Rgba,
    pub resize_handle: Rgba,
    pub resize_handle_hover: Rgba,
    pub command_bar_backdrop_tint: Rgba,
    pub command_bar_panel_tint: Rgba,
    pub command_bar_surface: Rgba,
    pub command_bar_panel_border: Rgba,
    pub command_bar_field_tint: Rgba,
    pub command_bar_field_border: Rgba,
    pub command_bar_placeholder: Rgba,
    pub command_bar_completion: Rgba,
    /// Command bar rows: the selected row's title is full strength, the
    /// others' a step back, the address and icons further.
    pub command_bar_row_selected_text: Rgba,
    pub command_bar_row_text: Rgba,
    pub command_bar_row_detail: Rgba,
    pub command_bar_row_icon: Rgba,
    pub command_bar_suggestion_selected: Rgba,
    pub incognito_banner_background: Rgba,
    pub incognito_banner_border: Rgba,
    pub incognito_banner_text: Rgba,
    pub find_bar_fill: Rgba,
    pub find_bar_text: Rgba,
    pub find_bar_placeholder: Rgba,
    pub find_bar_symbol: Rgba,
    pub find_bar_control: Rgba,
    pub find_bar_control_hover: Rgba,
    pub find_bar_control_disabled: Rgba,
    pub find_bar_divider: Rgba,
    pub find_bar_not_found: Rgba,
    pub tooltip_background: Rgba,
    pub tooltip_border: Rgba,
    pub tooltip_text: Rgba,
    pub tooltip_caption: Rgba,
    pub tooltip_key_background: Rgba,
    pub tooltip_key_base: Rgba,
    pub tooltip_key_text: Rgba,
    /// The Library's column of sections: a faint lift toward the list it stands over.
    pub library_section_selected: Rgba,
    pub library_section_hover: Rgba,
    pub library_section_text: Rgba,
    pub library_section_selected_text: Rgba,
    pub library_section_selected_icon: Rgba,
    /// What fills a chosen section's icon under its outline.
    pub library_section_selected_icon_fill: Rgba,
    pub library_column_light: Rgba,
    pub library_column_edge: Rgba,
    pub library_row_title: Rgba,
    pub library_row_detail: Rgba,
    pub library_card_fill: Rgba,
    /// A hovered row lifts faintly and brightens its name; its "…" stays dimmer.
    pub library_row_hover: Rgba,
    pub library_row_title_hover: Rgba,
    pub library_row_more: Rgba,
    /// An Easel's card: a framed panel inside the card, a pink mark over a bold name.
    pub library_easel_panel: Rgba,
    pub library_easel_panel_edge: Rgba,
    pub library_easel_title: Rgba,
    pub library_easel_mark: Rgba,
    /// A Space card's profile chip, sunk into the card, and its dim theme brush.
    pub library_space_chip: Rgba,
    pub library_space_avatar: Rgba,
    pub library_space_avatar_face: Rgba,
    pub library_space_card_control: Rgba,
    /// The Library's search: a faint magnifier before a brighter prompt.
    pub library_search_icon: Rgba,
    pub library_search_prompt: Rgba,
}

impl Theme {
    pub fn light() -> Self {
        Self {
            dark: false,
            solid_background: rgba8(246, 247, 249, 1.),
            incognito_background: rgba8(13, 16, 19, 1.),
            incognito_empty_page: rgba8(39, 39, 42, 1.),
            command_bar_neutral_selection: rgba8(97, 97, 97, 1.),
            internal_page_icon: rgba8(56, 113, 224, 1.),
            content_background: rgba8(255, 255, 255, 1.),
            row_hover: rgba8(0, 0, 0, 0.06),
            row_selected: rgba8(0, 0, 0, 0.11),
            sidebar_row_text: rgba8(0, 0, 0, 1.),
            sidebar_dim_text: rgba8(0, 0, 0, 0.56),
            standard_sidebar: false,
            sidebar_folder_stroke: rgba8(40, 40, 40, 1.),
            sidebar_folder_back: rgba8(150, 150, 150, 1.),
            sidebar_folder_fill: rgba8(255, 255, 255, 1.),
            sidebar_chrome_foreground: rgba8(0, 0, 0, 0.59),
            sidebar_chrome_disabled_foreground: rgba8(0, 0, 0, 0.25),
            sidebar_chrome_pressed_foreground: rgba8(0, 0, 0, 0.92),
            sidebar_chrome_hover: rgba8(0, 0, 0, 0.077),
            sidebar_chrome_pressed: rgba8(0, 0, 0, 0.103),
            sidebar_dock_foreground: rgba8(0, 0, 0, 0.21),
            split_focused_pane_border: rgba8(0, 0, 0, 1.),
            split_focused_pane_glow: rgba8(255, 255, 255, 1.),
            split_chip: rgba8(0, 0, 0, 0.05),
            split_chip_focused: rgba8(0, 0, 0, 0.1),
            current_url_row: rgba8(0, 0, 0, 0.06),
            current_url_row_hover: rgba8(0, 0, 0, 0.09),
            current_url_button_hover: rgba8(0, 0, 0, 0.077),
            row_close_hover: rgba8(0, 0, 0, 0.077),
            row_close_foreground: rgba8(0, 0, 0, 0.59),
            sidebar_divider: rgba8(0, 0, 0, 0.15),
            sidebar_overlay_border: rgba8(0, 0, 0, 0.18),
            sidebar_top_chrome_divider: rgba8(0, 0, 0, 0.14),
            sidebar_clear_button_foreground: rgba8(0, 0, 0, 0.34),
            sidebar_drop_target_band: rgba8(0, 0, 0, 0.25),
            sidebar_drop_indicator: rgba8(0, 0, 0, 0.84),
            primary_text: rgba8(0, 0, 0, 0.86),
            secondary_text: rgba8(0, 0, 0, 0.5),
            sidebar_pinned_slash: rgba8(0, 0, 0, 0.34),
            current_url_text: rgba8(0, 0, 0, 0.6),
            button_background: rgba8(0, 0, 0, 0.06),
            button_hover_background: rgba8(0, 0, 0, 0.1),
            button_border: rgba8(0, 0, 0, 0.12),
            button_hover_border: rgba8(0, 0, 0, 0.18),
            button_disabled_foreground: rgba8(0, 0, 0, 0.26),
            chrome_button_hover_background: rgba8(0, 0, 0, 0.08),
            chrome_button_pressed_background: rgba8(0, 0, 0, 0.12),
            chrome_button_hover_foreground: rgba8(0, 0, 0, 0.92),
            chrome_button_pressed_foreground: rgba8(0, 0, 0, 1.),
            chrome_button_highlight_glow: rgba8(0, 0, 0, 0.06),
            resize_handle: rgba8(0, 0, 0, 0.14),
            resize_handle_hover: rgba8(0, 0, 0, 0.24),
            command_bar_backdrop_tint: rgba8(255, 255, 255, 0.38),
            command_bar_surface: rgba8(246, 246, 246, 1.),
            command_bar_panel_tint: rgba8(246, 246, 246, 1.),
            command_bar_panel_border: rgba8(0, 0, 0, 0.14),
            command_bar_field_tint: rgba8(0, 0, 0, 0.05),
            command_bar_field_border: rgba8(0, 0, 0, 0.08),
            command_bar_placeholder: rgba8(0, 0, 0, 0.36),
            command_bar_completion: rgba8(0, 0, 0, 0.48),
            command_bar_row_selected_text: rgba8(0, 0, 0, 1.),
            command_bar_row_text: rgba8(0, 0, 0, 0.8),
            command_bar_row_detail: rgba8(0, 0, 0, 0.5),
            command_bar_row_icon: rgba8(0, 0, 0, 0.7),
            command_bar_suggestion_selected: rgba8(0, 0, 0, 0.07),
            incognito_banner_background: rgba8(0, 0, 0, 1.),
            incognito_banner_border: rgba8(255, 255, 255, 0.12),
            incognito_banner_text: rgba8(255, 255, 255, 0.86),
            find_bar_fill: rgba8(255, 255, 255, 1.),
            find_bar_text: rgba8(0, 0, 0, 0.8),
            find_bar_placeholder: rgba8(0, 0, 0, 0.4),
            find_bar_symbol: rgba8(0, 0, 0, 0.45),
            find_bar_control: rgba8(0, 0, 0, 0.85),
            find_bar_control_hover: rgba8(0, 0, 0, 0.06),
            find_bar_control_disabled: rgba8(0, 0, 0, 0.25),
            find_bar_divider: rgba8(0, 0, 0, 0.08),
            find_bar_not_found: rgba8(201, 51, 51, 1.),
            tooltip_background: rgba8(255, 255, 255, 1.),
            tooltip_border: rgba8(0, 0, 0, 0.1),
            tooltip_text: rgba8(0, 0, 0, 1.),
            tooltip_caption: rgba8(0, 0, 0, 0.66),
            tooltip_key_background: rgba8(235, 235, 235, 1.),
            tooltip_key_base: rgba8(190, 190, 190, 1.),
            tooltip_key_text: rgba8(0, 0, 0, 0.88),
            library_section_selected: rgba8(0, 0, 0, 0.07),
            library_section_hover: rgba8(0, 0, 0, 0.04),
            library_section_text: rgba8(0, 0, 0, 0.55),
            library_section_selected_text: rgba8(0, 0, 0, 1.),
            library_section_selected_icon: rgba8(0, 0, 0, 1.),
            library_section_selected_icon_fill: rgba8(255, 255, 255, 1.),
            library_column_light: rgba8(255, 255, 255, 0.35),
            library_column_edge: rgba8(255, 255, 255, 0.7),
            library_row_title: rgba8(0, 0, 0, 0.85),
            library_row_detail: rgba8(0, 0, 0, 0.5),
            library_card_fill: rgba8(0, 0, 0, 0.05),
            library_row_hover: rgba8(0, 0, 0, 0.05),
            library_row_title_hover: rgba8(0, 0, 0, 0.95),
            library_row_more: rgba8(0, 0, 0, 0.5),
            library_easel_panel: rgba8(0, 0, 0, 0.035),
            library_easel_panel_edge: rgba8(0, 0, 0, 0.05),
            library_easel_title: rgba8(0, 0, 0, 0.85),
            library_easel_mark: rgba8(220, 129, 132, 1.),
            library_space_chip: rgba8(0, 0, 0, 0.06),
            library_space_avatar: rgba8(0, 0, 0, 0.08),
            library_space_avatar_face: rgba8(0, 0, 0, 0.6),
            library_space_card_control: rgba8(0, 0, 0, 0.35),
            library_search_icon: rgba8(0, 0, 0, 0.35),
            library_search_prompt: rgba8(0, 0, 0, 0.5),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            solid_background: rgba8(0, 0, 0, 1.),
            incognito_background: rgba8(13, 16, 19, 1.),
            incognito_empty_page: rgba8(39, 39, 42, 1.),
            command_bar_neutral_selection: rgba8(48, 48, 48, 1.),
            internal_page_icon: rgba8(56, 113, 224, 1.),
            content_background: rgba8(20, 20, 22, 1.),
            row_hover: rgba8(255, 255, 255, 0.1),
            row_selected: rgba8(255, 255, 255, 0.2),
            sidebar_row_text: rgba8(217, 217, 217, 1.),
            sidebar_dim_text: rgba8(255, 255, 255, 0.45),
            standard_sidebar: false,
            sidebar_folder_stroke: rgba8(240, 240, 240, 1.),
            sidebar_folder_back: rgba8(150, 150, 150, 1.),
            sidebar_folder_fill: rgba8(0, 0, 0, 1.),
            sidebar_chrome_foreground: rgba8(255, 255, 255, 0.59),
            sidebar_chrome_disabled_foreground: rgba8(255, 255, 255, 0.25),
            sidebar_chrome_pressed_foreground: rgba8(255, 255, 255, 0.92),
            sidebar_chrome_hover: rgba8(255, 255, 255, 0.077),
            sidebar_chrome_pressed: rgba8(255, 255, 255, 0.103),
            sidebar_dock_foreground: rgba8(255, 255, 255, 0.21),
            split_focused_pane_border: rgba8(0, 0, 0, 1.),
            split_focused_pane_glow: rgba8(255, 255, 255, 1.),
            split_chip: rgba8(255, 255, 255, 0.07),
            split_chip_focused: rgba8(255, 255, 255, 0.16),
            current_url_row: rgba8(255, 255, 255, 0.1),
            current_url_row_hover: rgba8(255, 255, 255, 0.15),
            current_url_button_hover: rgba8(255, 255, 255, 0.077),
            row_close_hover: rgba8(255, 255, 255, 0.077),
            row_close_foreground: rgba8(255, 255, 255, 0.59),
            sidebar_divider: rgba8(255, 255, 255, 0.15),
            sidebar_overlay_border: rgba8(255, 255, 255, 0.3),
            sidebar_top_chrome_divider: rgba8(255, 255, 255, 0.2),
            sidebar_clear_button_foreground: rgba8(255, 255, 255, 0.3),
            sidebar_drop_target_band: rgba8(255, 255, 255, 0.45),
            sidebar_drop_indicator: rgba8(255, 255, 255, 0.96),
            primary_text: rgba8(255, 255, 255, 0.92),
            secondary_text: rgba8(255, 255, 255, 0.58),
            sidebar_pinned_slash: rgba8(255, 255, 255, 0.3),
            current_url_text: rgba8(255, 255, 255, 0.6),
            button_background: rgba8(255, 255, 255, 0.1),
            button_hover_background: rgba8(255, 255, 255, 0.16),
            button_border: rgba8(255, 255, 255, 0.12),
            button_hover_border: rgba8(255, 255, 255, 0.2),
            button_disabled_foreground: rgba8(255, 255, 255, 0.32),
            chrome_button_hover_background: rgba8(255, 255, 255, 0.14),
            chrome_button_pressed_background: rgba8(255, 255, 255, 0.2),
            chrome_button_hover_foreground: rgba8(255, 255, 255, 0.98),
            chrome_button_pressed_foreground: rgba8(255, 255, 255, 1.),
            chrome_button_highlight_glow: rgba8(255, 255, 255, 0.1),
            resize_handle: rgba8(255, 255, 255, 0.16),
            resize_handle_hover: rgba8(255, 255, 255, 0.28),
            command_bar_backdrop_tint: rgba8(0, 0, 0, 0.34),
            command_bar_surface: rgba8(54, 53, 52, 1.),
            command_bar_panel_tint: rgba8(26, 26, 26, 1.),
            command_bar_panel_border: rgba8(255, 255, 255, 0.12),
            command_bar_field_tint: rgba8(255, 255, 255, 0.06),
            command_bar_field_border: rgba8(255, 255, 255, 0.08),
            command_bar_placeholder: rgba8(255, 255, 255, 0.36),
            command_bar_completion: rgba8(255, 255, 255, 0.5),
            command_bar_row_selected_text: rgba8(255, 255, 255, 1.),
            command_bar_row_text: rgba8(255, 255, 255, 0.8),
            command_bar_row_detail: rgba8(255, 255, 255, 0.5),
            command_bar_row_icon: rgba8(255, 255, 255, 0.7),
            command_bar_suggestion_selected: rgba8(255, 255, 255, 0.1),
            incognito_banner_background: rgba8(0, 0, 0, 1.),
            incognito_banner_border: rgba8(255, 255, 255, 0.12),
            incognito_banner_text: rgba8(255, 255, 255, 0.86),
            find_bar_fill: rgba8(21, 28, 48, 1.),
            find_bar_text: rgba8(255, 255, 255, 0.8),
            find_bar_placeholder: rgba8(255, 255, 255, 0.45),
            find_bar_symbol: rgba8(255, 255, 255, 0.55),
            find_bar_control: rgba8(255, 255, 255, 0.9),
            find_bar_control_hover: rgba8(255, 255, 255, 0.1),
            find_bar_control_disabled: rgba8(255, 255, 255, 0.3),
            find_bar_divider: rgba8(0, 0, 0, 0.1),
            find_bar_not_found: rgba8(201, 51, 51, 1.),
            tooltip_background: rgba8(0, 0, 0, 1.),
            tooltip_border: rgba8(255, 255, 255, 0.1),
            tooltip_text: rgba8(217, 217, 217, 1.),
            tooltip_caption: rgba8(217, 217, 217, 0.66),
            tooltip_key_background: rgba8(204, 204, 204, 1.),
            tooltip_key_base: rgba8(128, 128, 128, 1.),
            tooltip_key_text: rgba8(0, 0, 0, 0.92),
            library_section_selected: rgba8(255, 255, 255, 0.08),
            library_section_hover: rgba8(255, 255, 255, 0.045),
            library_section_text: rgba8(255, 255, 255, 0.62),
            library_section_selected_text: rgba8(222, 222, 222, 1.),
            library_section_selected_icon: rgba8(255, 255, 255, 1.),
            library_section_selected_icon_fill: rgba8(0, 0, 0, 1.),
            library_column_light: rgba8(255, 255, 255, 0.045),
            library_column_edge: rgba8(255, 255, 255, 0.035),
            library_row_title: rgba8(255, 255, 255, 0.74),
            library_row_detail: rgba8(255, 255, 255, 0.55),
            library_card_fill: rgba8(255, 255, 255, 0.055),
            library_row_hover: rgba8(255, 255, 255, 0.085),
            library_row_title_hover: rgba8(255, 255, 255, 0.85),
            library_row_more: rgba8(255, 255, 255, 0.6),
            library_easel_panel: rgba8(255, 255, 255, 0.055),
            library_easel_panel_edge: rgba8(255, 255, 255, 0.035),
            library_easel_title: rgba8(255, 255, 255, 0.85),
            library_easel_mark: rgba8(220, 129, 132, 1.),
            library_space_chip: rgba8(0, 0, 0, 0.12),
            library_space_avatar: rgba8(255, 255, 255, 0.09),
            library_space_avatar_face: rgba8(255, 255, 255, 0.9),
            library_space_card_control: rgba8(255, 255, 255, 0.3),
            library_search_icon: rgba8(255, 255, 255, 0.3),
            library_search_prompt: rgba8(255, 255, 255, 0.52),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_fonts_are_read_only_for_the_first_named_family() {
        let fonts = ThemeFonts::default();
        let unexpected = || panic!("unexpected font lookup");
        assert!(fonts.resolve(None, unexpected).is_none());
        assert!(fonts.resolve(Some("Missing"), || vec!["Avenir Next".into(), "Inter".into()]).is_none());
        assert_eq!(fonts.resolve(Some("Inter"), unexpected).as_deref(), Some("Inter"));
        assert!(fonts.resolve(Some("inter"), unexpected).is_none());
        assert!(fonts.resolve(None, unexpected).is_none());
        assert_eq!(fonts.resolve(Some("Avenir Next"), unexpected).as_deref(), Some("Avenir Next"));

        let other = ThemeFonts::default();
        assert!(other.resolve(Some("Inter"), Vec::new).is_none());
        assert!(other.resolve(Some("Inter"), unexpected).is_none());
    }

    fn contrast(background: Rgba, text: Rgba) -> f64 {
        let luminance = |color: Rgba| {
            openarc_core::space_theme::luminance(openarc_core::import::sidebar::CoreThemeColor {
                red: color.r.into(),
                green: color.g.into(),
                blue: color.b.into(),
            })
        };
        let ink = luminance(background.blend(text));
        let surface = luminance(background);
        (ink.max(surface) + 0.05) / (ink.min(surface) + 0.05)
    }

    #[test]
    fn editing_a_space_follows_the_sidebar_ink_in_both_directions() {
        let mut theme = Theme::light();
        for (ink, surface) in
            [(rgba8(51, 4, 31, 1.), rgba8(175, 138, 140, 1.)), (rgba8(231, 226, 243, 1.), rgba8(39, 39, 42, 1.))]
        {
            theme.sidebar_row_text = ink;
            let (text, prompt) = theme.space_input_colors();
            assert_eq!(text, ink);
            assert!(contrast(surface, text) >= 4.5);
            assert!(contrast(surface, prompt) >= 4.5);
            assert!(prompt.a < text.a);
            theme = Theme::dark();
        }
    }

    #[test]
    fn library_search_stays_legible_over_the_shaded_space_list() {
        for (theme, fill) in [(Theme::light(), rgba8(149, 117, 135, 1.)), (Theme::dark(), rgba8(81, 85, 96, 1.))] {
            let (text, prompt) = theme.space_library_input_colors();
            assert!(contrast(fill, text) >= 4.5);
            assert!(contrast(fill, prompt) >= 4.5);
            assert!(contrast(fill, prompt) < contrast(fill, text));
        }
    }

    #[test]
    fn light_sidebar_labels_are_legible_at_rest_and_on_hover() {
        let theme = Theme::light();
        for background in [theme.solid_background, theme.solid_background.blend(theme.row_hover)] {
            assert!(contrast(background, theme.sidebar_dim_text) >= 4.5);
        }
    }

    #[test]
    fn empty_window_prompts_are_legible_on_their_actual_fills() {
        for incognito in [false, true] {
            for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
                let theme = Theme::for_appearance(appearance, incognito, None);
                let background = theme.solid_background;
                assert_eq!(theme.new_tab_text(false), theme.sidebar_dim_text);
                assert!(contrast(background.blend(theme.row_selected), theme.new_tab_text(true)) >= 4.5);
                for fill in [theme.current_url_row, theme.current_url_row_hover] {
                    assert!(contrast(background.blend(fill), theme.address_prompt()) >= 4.5);
                }
            }
        }
    }

    #[test]
    fn new_tab_prompt_contrasts_with_the_panel_in_both_appearances() {
        let light = Theme::for_appearance(WindowAppearance::Light, false, None);
        let prompt = light.command_prompt(true);
        assert!(contrast(light.command_bar_panel_tint, prompt) >= 4.5);
        assert_eq!(prompt.a, 1.);
        assert_eq!(prompt.r, prompt.g);
        assert_eq!(prompt.g, prompt.b);
        let next = prompt.r + 1. / 255.;
        let lighter = Rgba { r: next, g: next, b: next, a: 1. };
        assert!(contrast(light.command_bar_panel_tint, lighter) < 4.5);
        assert!(
            contrast(light.command_bar_panel_tint, prompt) < contrast(light.command_bar_panel_tint, light.primary_text)
        );
        let dark = Theme::for_appearance(WindowAppearance::Dark, false, None);
        assert!(contrast(dark.command_bar_surface, dark.command_prompt(true)) >= 4.5);
        assert_eq!(light.command_prompt(false).a, 0.25);
        let interface = openarc_core::chrome_theme::parse("Custom".into(), "{}".into()).unwrap();
        let themed = Theme::for_appearance(WindowAppearance::Light, false, Some(&interface));
        assert_eq!(themed.command_prompt(true).a, 0.25);
    }

    #[test]
    fn custom_sidebar_prompt_colors_keep_their_original_roles() {
        let interface = openarc_core::chrome_theme::parse(
            "Custom".into(),
            r##"{"dark":{"sidebarDimText":"#aabbcc","commandBarPlaceholder":"#445566"}}"##.into(),
        )
        .unwrap();
        let custom = Theme::for_appearance(WindowAppearance::Light, true, Some(&interface));
        for theme in [custom, Theme::light(), Theme::dark()] {
            assert_eq!(theme.new_tab_text(true), theme.sidebar_dim_text);
            assert_eq!(theme.address_prompt(), theme.command_bar_placeholder);
        }
    }

    #[test]
    fn incognito_chrome_keeps_dark_foregrounds_on_slate_in_both_appearances() {
        let dark = Theme::dark();
        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            let theme = Theme::for_appearance(appearance, true, None);
            assert!(theme.dark);
            assert_eq!(theme.solid_background, dark.incognito_background);
            assert_eq!(theme.content_background, dark.incognito_empty_page);
            assert_eq!(theme.sidebar_row_text, dark.sidebar_row_text);
            assert_eq!(theme.sidebar_dim_text, dark.sidebar_dim_text);
            assert_eq!(theme.secondary_text, dark.secondary_text);
            assert_eq!(theme.current_url_text, dark.current_url_text);
            assert_eq!(theme.sidebar_chrome_foreground, dark.sidebar_chrome_foreground);
        }
        let regular = Theme::for_appearance(WindowAppearance::Light, false, None);
        assert!(!regular.dark);
        assert_eq!(regular.solid_background, Theme::light().solid_background);
        assert_eq!(regular.sidebar_row_text, Theme::light().sidebar_row_text);
    }
}

/// Desktop sans faces in the order a Linux interface prefers them; the first one installed wins.
#[cfg(target_os = "linux")]
const LINUX_UI_FONTS: &[&str] =
    &["Cantarell", "Ubuntu", "Noto Sans", "Inter", "DejaVu Sans", "Liberation Sans", "Nimbus Sans"];

#[cfg(target_os = "linux")]
static LINUX_UI_FONT: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Picks the interface font among the installed ones. Linux has no family name every desktop resolves.
pub fn choose_ui_font(_cx: &gpui::App) {
    #[cfg(target_os = "linux")]
    {
        let installed = _cx.text_system().all_font_names();
        let font = LINUX_UI_FONTS
            .iter()
            .find(|font| installed.iter().any(|name| name == *font))
            .copied()
            .unwrap_or(".SystemUIFont");
        let _ = LINUX_UI_FONT.set(font);
    }
}

/// The system's accent color, as the AppKit controls take it (`NSColor.controlAccentColor`): macOS's default blue.
pub fn accent_color() -> gpui::Hsla {
    gpui::rgb(0x0a84ff).into()
}

/// How many lines `text` wraps to at `width`, in the system font of this size and weight.
pub(super) fn text_lines(text: &str, size: f32, weight: FontWeight, width: f32, window: &mut Window) -> usize {
    let font = gpui::Font { weight, ..gpui::font(ui_font_family()) };
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_text(SharedString::from(text.to_owned()), px(size), &[run], Some(px(width)), None)
        .map(|lines| lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum())
        .unwrap_or(1)
}

/// The interface font: the system's own on each platform.
pub fn ui_font_family() -> &'static str {
    #[cfg(target_os = "macos")]
    return ".SystemUIFont";
    #[cfg(target_os = "windows")]
    return "Segoe UI";
    #[cfg(target_os = "linux")]
    return LINUX_UI_FONT.get().copied().unwrap_or(".SystemUIFont");
}
