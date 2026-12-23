// BrowserStrings+MobileSettings.swift

extension BrowserStrings {
    static var contextUndo: String { BrowserAppLanguage.localized(
        "browser.context.undo",
        comment: "Button that takes back the last action.",
    ) }

    static var toastArchived: String { BrowserAppLanguage.localized(
        "browser.toast.archived",
        comment: "Toast shown after a tab closes and goes to the Archive.",
    ) }

    static func commandBarAskAI(_ providerName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.command_bar.ask_ai",
                comment: "Command bar suggestion title for opening the query in the selected AI provider.",
            ),
            providerName,
        )
    }

    static func commandBarSiteSearchOffer(_ siteName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.command_bar.site_search.offer",
                comment: "Hint at the end of the command bar field, before a Tab key cap. %@ is a site name.",
            ),
            siteName,
        )
    }

    static func commandBarSiteSearchScope(_ siteName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.command_bar.site_search.scope",
                comment: "Accessibility label of the chip of the site the command bar searches. %@ is a site name.",
            ),
            siteName,
        )
    }

    static var settingsAISearchProvider: String { BrowserAppLanguage.localized(
        "browser.settings.ai_search_provider",
        comment: "AI provider picker title.",
    ) }

    static var settingsAutomaticArchivalNever: String { BrowserAppLanguage.localized(
        "browser.settings.automatic_archival.never",
        comment: "Temporary tab lifetime option that never archives tabs automatically.",
    ) }

    static var settingsSiteSearchAdd: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.add",
        comment: "Button that adds a site search.",
    ) }

    static var settingsSiteSearchKeyword: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.keyword",
        comment: "Placeholder of a site search's shortcut field.",
    ) }

    static var settingsSiteSearchName: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.name",
        comment: "Placeholder of a site search's name field.",
    ) }

    static var settingsSiteSearchRestoreDefaults: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.restore_defaults",
        comment: "Button that adds back the built-in site searches that were removed.",
    ) }

    static var settingsSiteSearchTitle: String { BrowserAppLanguage.localized(
        "browser.settings.site_search",
        comment: "Settings section of sites the command bar can search with Tab.",
    ) }

    static var settingsSiteSearchURL: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.url",
        comment: "Placeholder of a site search's address field; %s stands for the query.",
    ) }
}
