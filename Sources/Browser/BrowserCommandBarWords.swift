// BrowserCommandBarWords.swift

import Foundation

// MARK: - Command bar words and symbols

/// The words the command bar also finds each command by, and its symbol. `script/gpui_shell/shortcut_catalog.py`
/// writes the GPUI shell's catalog (`Desktop/openarc-shell/src/ui/settings/shortcut_catalog.rs`) from these tables.
extension BrowserCommandID {
    /// Pane position of a Switch to Split Pane command, counted from 0.
    var splitPaneIndex: Int {
        switch self {
        case .focusSplitPane2: 1
        case .focusSplitPane3: 2
        case .focusSplitPane4: 3
        default: 0
        }
    }

    var commandBarSearchAliases: [String] {
        switch self {
        case .openSettings:
            ["settings", "preferences", "app settings", "native settings"]
        case .setAsDefaultBrowser:
            ["default browser", "set default browser", "make default browser"]
        case .newTab:
            ["new tab", "open tab", "create tab"]
        case .openLocation:
            ["open location", "edit url", "edit address", "current url", "address bar"]
        case .restoreLastClosedTab:
            ["restore tab", "reopen tab", "reopen closed tab", "last closed tab", "undo close tab"]
        case .zoomIn:
            ["zoom in", "bigger", "larger text"]
        case .zoomOut:
            ["zoom out", "smaller", "smaller text"]
        case .resetZoom:
            ["actual size", "reset zoom", "zoom 100"]
        case .stopLoading:
            ["stop", "stop loading"]
        case .exit:
            ["exit", "escape"]
        case .inspectElements:
            ["inspect", "inspect elements", "element picker"]
        case .javaScriptConsole:
            ["console", "javascript console", "js console"]
        case .manageSpaces:
            ["manage spaces", "spaces"]
        case .translatePage:
            ["translate", "translate page"]
        case .addBottomSplit:
            ["add bottom split", "split bottom"]
        case .addTopSplit:
            ["add top split", "split top"]
        case .addRightSplit:
            ["add right split", "split right"]
        case .addLeftSplit:
            ["add left split", "split left"]
        case .capturePortrait:
            ["portrait", "capture in portrait mode", "screenshot"]
        case .blankWindow:
            ["blank window", "new window"]
        case .viewMedia:
            ["media", "view media", "images"]
        case .networkInspector:
            ["network", "network inspector", "requests"]
        case .toggleDeveloperMode:
            ["developer mode", "dev mode", "developer"]
        case .editBoost:
            [
                "boost",
                "new boost",
                "edit boost",
                "customize page",
                "custom css",
                "custom javascript",
                "zap",
                "colors",
                "font",
            ]
        case .viewBoosts:
            ["boosts", "view boosts", "manage boosts", "library"]
        case .newEasel:
            ["easel", "new easel", "whiteboard", "draw", "canvas", "sketch"]
        case .viewEasels:
            ["easels", "view easels", "library"]
        case .newNote:
            ["note", "new note", "notes", "write", "jot", "markdown"]
        case .newNoteInSplitView:
            ["note in split", "new note in split view", "split note", "note beside"]
        case .exportNotes:
            ["export notes", "notes export", "save notes", "markdown"]
        case .whatsNew:
            ["what's new", "whats new", "release notes", "changelog", "changes", "update", "new version"]
        case .importNotes:
            ["import notes", "notes import", "markdown"]
        case .newChat:
            ["new chat", "chat", "ask", "assistant", "agent", "chatgpt", "ai"]
        case .toggleChat:
            ["chat", "show chat", "hide chat", "assistant", "agent", "chatgpt", "ai"]
        case .editSpaceTheme:
            ["theme", "edit theme", "color"]
        case .togglePictureInPicture:
            ["picture in picture", "pip", "floating video"]
        case .joinMeeting:
            ["join meeting", "meeting", "call", "calendar", "zoom", "meet", "teams"]
        case .muteAllTabs:
            ["mute all tabs", "silence", "sound off"]
        case .unmuteAllTabs:
            ["unmute all tabs", "sound on"]
        case .shareTab:
            ["share", "share page", "share tab"]
        case .developerTools:
            ["developer tools", "devtools", "inspect", "web inspector", "console"]
        case .viewSource:
            ["view source", "page source", "source code", "html"]
        case .newWindow:
            ["new window", "open window"]
        case .newIncognitoWindow:
            ["incognito", "private window", "new private window"]
        case .newLittleWindow:
            ["small window", "mini window", "new little window"]
        case .openHistory:
            ["history", "open history", "browser history"]
        case .toggleBookmark:
            ["bookmark", "add bookmark", "remove bookmark", "star"]
        case .archiveTab:
            ["archive tab", "close tab", "close current tab"]
        case .viewArchive:
            ["view archive", "open archive", "archived tabs", "restore closed tabs"]
        case .clearArchive:
            ["clear archive", "empty archive", "delete archived tabs"]
        case .savePage:
            ["save page", "save as", "download page"]
        case .printPage:
            ["print page", "print current page"]
        case .copyLink:
            ["copy link", "copy url", "copy address", "copy current url"]
        case .copyLinkAsMarkdown:
            ["copy markdown", "markdown link", "copy url as markdown", "copy link as markdown"]
        case .copyLinkAsQuote:
            ["copy quote", "quote link", "copy url as quote", "link to highlight", "link to text"]
        case .showMobileTabs:
            ["iphone tabs", "ipad tabs", "mobile tabs", "phone tabs", "other devices", "tabs from other devices"]
        case .describeBoost:
            ["describe boost", "boost from description", "ai boost", "create extension", "describe extension"]
        case .watchPage:
            ["notify me", "watch page", "price drop", "track changes", "alert me", "monitor page"]
        case .toggleSiteDarkMode:
            ["dark mode", "dark mode for this site", "night mode", "dark theme", "invert"]
        case .highlightSelection:
            ["highlight", "highlight selection", "quick note", "add to note", "mark text"]
        case .toggleVideoViewer:
            ["video viewer", "video", "watch video", "theater", "isolate video"]
        case .hideDistractingItems:
            ["hide distracting items", "hide items", "zap", "remove ads", "hide element", "declutter"]
        case .summarizePage:
            ["summarize", "summary", "summarize page", "tldr", "sum up"]
        case .toggleReader:
            ["reader", "reader mode", "show reader", "hide reader", "read article"]
        case .backToSearchResults:
            ["back to search results", "search results", "go back to results"]
        case .findInPage:
            ["find", "find in page", "search page"]
        case .findAndReplace:
            ["find replace", "find and replace", "replace"]
        case .findNext:
            ["find next", "next match", "next result"]
        case .findPrevious:
            ["find previous", "previous match", "previous result"]
        case .jumpToSelection:
            ["jump selection", "jump to selection"]
        case .clearTemporaryTabs:
            ["clear temporary tabs", "clear temp tabs", "temporary tabs"]
        case .viewDownloads:
            ["downloads", "view downloads", "show downloads", "downloaded files"]
        case .viewLibrary:
            ["library", "media", "view library", "manage spaces"]
        case .togglePinTab:
            ["pin tab", "unpin tab", "pin", "unpin"]
        case .duplicateTab:
            ["duplicate tab", "duplicate", "copy tab"]
        case .pasteURLAsNewTab:
            ["paste url", "paste as new tab", "paste and go", "open clipboard"]
        case .renameTab:
            ["rename tab", "rename"]
        case .resetTabToPinnedURL:
            ["reset tab", "original url", "pinned url", "back to pinned url"]
        case .resetSpaceTabs:
            ["reset tabs", "reset all tabs", "reset space", "original urls"]
        case .collapseAllFolders:
            ["collapse folders", "collapse all folders", "close folders"]
        case .expandAllFolders:
            ["expand folders", "expand all folders", "open folders"]
        case .newSpace:
            ["new space", "create space", "add space"]
        case .newFolder:
            ["new folder", "create folder", "folder"]
        case .captureFullPage:
            ["capture", "screenshot", "capture full page", "full page screenshot"]
        case .captureArea:
            ["capture area", "screenshot area", "capture part", "snip"]
        case .selectNextTab:
            ["next tab", "select next tab"]
        case .selectPreviousTab:
            ["previous tab", "select previous tab"]
        case .selectNextTabAlternate,
             .selectPreviousTabAlternate:
            []
        case .revealCurrentTab:
            ["reveal current tab", "reveal tab", "show tab in sidebar", "find tab in sidebar"]
        case .tidyTodayTabs:
            ["tidy tabs", "tidy today tabs", "organize tabs", "group tabs", "sort tabs"]
        case .openExtensions:
            ["extensions", "open extensions", "site controls", "control center"]
        case .selectNextSpace:
            ["next space", "switch space"]
        case .selectPreviousSpace:
            ["previous space", "switch space"]
        case .goToSidebarItem1,
             .goToSidebarItem2,
             .goToSidebarItem3,
             .goToSidebarItem4,
             .goToSidebarItem5,
             .goToSidebarItem6,
             .goToSidebarItem7,
             .goToSidebarItem8:
            ["tab \(sidebarItemIndex + 1)", "sidebar item \(sidebarItemIndex + 1)", "go to tab"]
        case .goToLastSidebarItem:
            ["last tab", "last sidebar item"]
        case .goBack:
            ["back", "go back", "previous page"]
        case .goForward:
            ["forward", "go forward", "next page"]
        case .reload:
            ["reload", "refresh", "soft refresh"]
        case .forceReload:
            ["force reload", "force refresh", "hard reload", "hard refresh", "reload ignoring cache", "ignore cache"]
        case .clearCacheAndRefresh:
            ["clear cache", "clear cache refresh", "clear cache and refresh", "empty cache", "empty cache and refresh"]
        case .clearCookiesAndRefresh:
            [
                "clear cookies",
                "clear cookies refresh",
                "clear cookies and refresh",
                "delete cookies",
                "delete cookies and refresh",
            ]
        case .addSplitView:
            ["split view", "add split view", "new split", "split screen", "side by side"]
        case .closeSplitPane:
            ["close split pane", "close pane", "close split"]
        case .separateTabFromSplit:
            ["separate page", "separate tab", "remove from split", "unsplit tab"]
        case .separateSplitView:
            ["separate all tabs", "exit split view", "end split view", "unsplit"]
        case .toggleSplitOrientation:
            ["convert split", "vertical split", "horizontal split", "rotate split", "split orientation"]
        case .focusSplitPane1,
             .focusSplitPane2,
             .focusSplitPane3,
             .focusSplitPane4:
            ["split pane \(splitPaneIndex + 1)", "switch split pane", "focus pane"]
        case .focusNextSplitPane:
            ["next split pane", "next pane"]
        case .expandCurrentSplit:
            ["expand split", "maximize pane", "expand pane", "show all split panes"]
        case .focusPreviousSplitPane:
            ["previous split pane", "previous pane"]
        case .toggleSidebar:
            ["sidebar", "toggle sidebar", "show sidebar", "hide sidebar"]
        case .toggleSidebarRail:
            ["sidebar icons", "icons only", "icon rail", "collapse sidebar", "compact sidebar", "sidebar titles"]
        case .toggleSidebarPosition:
            ["sidebar right", "sidebar left", "move sidebar", "sidebar position", "right sidebar"]
        case .toggleBookmarksBar:
            ["bookmarks bar", "bookmark bar", "toggle bookmarks bar", "show bookmarks bar", "hide bookmarks bar"]
        case .toggleSiteToolbar:
            ["toolbar", "url bar", "address bar", "show toolbar", "hide toolbar"]
        case .customizeToolbar:
            ["customize toolbar", "edit toolbar", "toolbar buttons", "add button to toolbar"]
        }
    }

    var commandBarSystemImageName: String {
        switch self {
        case .openSettings:
            "gearshape"
        case .setAsDefaultBrowser:
            "globe"
        case .newTab:
            "plus"
        case .openLocation:
            "link"
        case .restoreLastClosedTab:
            "arrow.uturn.backward.circle"
        case .zoomIn:
            "plus.magnifyingglass"
        case .zoomOut:
            "minus.magnifyingglass"
        case .resetZoom:
            "1.magnifyingglass"
        case .stopLoading:
            "xmark"
        case .exit:
            "escape"
        case .inspectElements:
            "cursorarrow.rays"
        case .javaScriptConsole:
            "terminal"
        case .manageSpaces:
            "square.on.square"
        case .translatePage:
            "character.book.closed"
        case .addBottomSplit:
            "rectangle.split.1x2"
        case .addTopSplit:
            "rectangle.split.1x2"
        case .addRightSplit:
            "rectangle.split.2x1"
        case .addLeftSplit:
            "rectangle.split.2x1"
        case .capturePortrait:
            "person.crop.rectangle"
        case .blankWindow:
            "macwindow.badge.plus"
        case .viewMedia:
            "photo.on.rectangle"
        case .networkInspector:
            "network"
        case .toggleDeveloperMode:
            "hammer"
        case .editBoost:
            "paintbrush.pointed"
        case .viewBoosts:
            "paintbrush.pointed"
        case .newEasel,
             .viewEasels:
            "scribble.variable"
        case .newNote:
            BrowserNoteURL.symbolName
        case .newChat:
            "square.and.pencil"
        case .toggleChat:
            BrowserChatURL.symbolName
        case .newNoteInSplitView:
            "rectangle.split.2x1"
        case .exportNotes:
            "square.and.arrow.up"
        case .whatsNew:
            "newspaper"
        case .importNotes:
            "square.and.arrow.down"
        case .editSpaceTheme:
            "paintpalette"
        case .togglePictureInPicture:
            "pip"
        case .joinMeeting:
            "video"
        case .muteAllTabs:
            "speaker.slash"
        case .unmuteAllTabs:
            "speaker.wave.2"
        case .shareTab:
            "square.and.arrow.up"
        case .developerTools:
            "hammer"
        case .viewSource:
            "chevron.left.forwardslash.chevron.right"
        case .newWindow:
            "macwindow"
        case .newIncognitoWindow:
            "eye.slash"
        case .newLittleWindow:
            "macwindow.badge.plus"
        case .openHistory:
            "clock.arrow.circlepath"
        case .toggleBookmark:
            "star"
        case .archiveTab,
             .viewArchive:
            "archivebox"
        case .clearArchive:
            "trash"
        case .savePage:
            "square.and.arrow.down"
        case .printPage:
            "printer"
        case .copyLink:
            "link"
        case .copyLinkAsMarkdown:
            "text.badge.plus"
        case .copyLinkAsQuote:
            "text.quote"
        case .showMobileTabs:
            "iphone"
        case .describeBoost:
            "wand.and.stars"
        case .watchPage:
            "bell.badge"
        case .toggleSiteDarkMode:
            "moon"
        case .highlightSelection:
            "highlighter"
        case .toggleVideoViewer:
            "play.rectangle"
        case .hideDistractingItems:
            "eye.slash"
        case .summarizePage:
            "sparkles.rectangle.stack"
        case .toggleReader:
            "doc.plaintext"
        case .backToSearchResults:
            "magnifyingglass.circle"
        case .findInPage:
            "doc.text.magnifyingglass"
        case .findAndReplace:
            "arrow.triangle.2.circlepath"
        case .findNext:
            "chevron.down"
        case .findPrevious:
            "chevron.up"
        case .jumpToSelection:
            "text.cursor"
        case .clearTemporaryTabs:
            "xmark.circle"
        case .viewDownloads:
            "arrow.down.circle"
        case .viewLibrary:
            "books.vertical"
        case .togglePinTab:
            "pin"
        case .duplicateTab:
            "plus.square.on.square"
        case .pasteURLAsNewTab:
            "doc.on.clipboard"
        case .renameTab:
            "pencil"
        case .resetTabToPinnedURL:
            "arrow.uturn.backward"
        case .resetSpaceTabs:
            "arrow.counterclockwise"
        case .collapseAllFolders:
            "folder"
        case .expandAllFolders:
            "folder.fill"
        case .newSpace:
            "plus.rectangle.on.rectangle"
        case .newFolder:
            "folder.badge.plus"
        case .captureFullPage:
            "camera.viewfinder"
        case .captureArea:
            "crop"
        case .selectNextTab:
            "arrow.down.square"
        case .selectPreviousTab,
             .selectPreviousTabAlternate:
            "arrow.up.square"
        case .selectNextTabAlternate:
            "arrow.down.square"
        case .revealCurrentTab:
            "scope"
        case .tidyTodayTabs:
            "wand.and.sparkles"
        case .openExtensions:
            "puzzlepiece.extension"
        case .selectNextSpace:
            "arrow.right.square"
        case .selectPreviousSpace:
            "arrow.left.square"
        case .goToSidebarItem1,
             .goToSidebarItem2,
             .goToSidebarItem3,
             .goToSidebarItem4,
             .goToSidebarItem5,
             .goToSidebarItem6,
             .goToSidebarItem7,
             .goToSidebarItem8:
            "\(sidebarItemIndex + 1).circle"
        case .goToLastSidebarItem:
            "9.circle"
        case .goBack:
            "chevron.left"
        case .goForward:
            "chevron.right"
        case .reload:
            "arrow.clockwise"
        case .forceReload:
            "arrow.clockwise.circle"
        case .clearCacheAndRefresh:
            "externaldrive"
        case .clearCookiesAndRefresh:
            "trash"
        case .addSplitView:
            "rectangle.split.2x1"
        case .closeSplitPane:
            "xmark.rectangle"
        case .separateSplitView,
             .separateTabFromSplit:
            "rectangle.on.rectangle"
        case .toggleSplitOrientation:
            "rectangle.split.1x2"
        case .focusSplitPane1,
             .focusSplitPane2,
             .focusSplitPane3,
             .focusSplitPane4:
            "\(splitPaneIndex + 1).square"
        case .focusNextSplitPane:
            "arrow.right.square"
        case .expandCurrentSplit:
            "arrow.up.left.and.arrow.down.right"
        case .focusPreviousSplitPane:
            "arrow.left.square"
        case .toggleSidebar,
             .toggleSidebarRail:
            "sidebar.left"
        case .toggleSidebarPosition:
            "sidebar.right"
        case .toggleBookmarksBar:
            "book"
        case .toggleSiteToolbar:
            "menubar.rectangle"
        case .customizeToolbar:
            "slider.horizontal.below.rectangle"
        }
    }
}
