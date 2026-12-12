// BrowserStrings+ProtocolHandlers.swift

import Foundation

/// Websites that open a scheme's links (`navigator.registerProtocolHandler`): the prompt and Settings ▸ Links.
extension BrowserStrings {
    static func protocolHandlerPromptMessage(kind: String, host: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.protocol_handler.prompt_message",
                comment: "Prompt detail when a site asks to open links of a kind; arguments: the kind (email), the site.",
            ),
            kind,
            host,
        )
    }

    static let protocolHandlerAllow = NSLocalizedString(
        "browser.protocol_handler.allow",
        comment: "Prompt button that lets a site open links of a kind.",
    )

    static let protocolHandlerDeny = NSLocalizedString(
        "browser.protocol_handler.deny",
        comment: "Prompt button that refuses a site's request to open links.",
    )

    static let settingsEmailLinksSection = NSLocalizedString(
        "browser.settings.email_links_section",
        comment: "Settings ▸ Links section title for email links from other apps.",
    )

    static let settingsEmailLinksFromOtherApps = NSLocalizedString(
        "browser.settings.email_links_from_other_apps",
        comment: "Settings ▸ Links switch: other apps' email links open in OpenArc.",
    )

    static let settingsEmailLinksFromOtherAppsDetail = NSLocalizedString(
        "browser.settings.email_links_from_other_apps_detail",
        comment: "Settings ▸ Links switch detail for email links from other apps.",
    )

    static let settingsProtocolHandlersSection = NSLocalizedString(
        "browser.settings.protocol_handlers_section",
        comment: "Settings ▸ Links section listing the sites that open links of a kind.",
    )

    static let settingsProtocolHandlersDetail = NSLocalizedString(
        "browser.settings.protocol_handlers_detail",
        comment: "Settings ▸ Links detail above the sites that open links.",
    )

    static let settingsProtocolHandlersEmpty = NSLocalizedString(
        "browser.settings.protocol_handlers_empty",
        comment: "Settings ▸ Links when no site opens links.",
    )

    /// A handler's second line: "Opens email links".
    static func settingsProtocolHandlerKind(_ kind: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.settings.protocol_handler_kind",
                comment: "Settings ▸ Links: what a site opens; the argument is the kind of link (email).",
            ),
            kind,
        )
    }
}
