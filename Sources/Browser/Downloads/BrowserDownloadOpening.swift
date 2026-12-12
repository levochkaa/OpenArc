// BrowserDownloadOpening.swift

import AppKit
import Quartz

// MARK: - BrowserDownloadOpening

/// What a click on a finished download does, in the sidebar's tray, the Library and the
/// downloads list: a video, a song, a picture or a PDF the window's engine shows opens in
/// the file viewer over the window (`BrowserDownloadViewer`); any other file opens in the
/// app the system has for it, as Finder's Open does: a disk image mounts, an app starts,
/// an archive unpacks. The core's rules say which files the engine shows.
@MainActor enum BrowserDownloadOpening {
    /// The engine the viewer's page would use: the one new pages open in, as the app tells
    /// it at launch; WebKit until then.
    static var engine: () -> CoreFileViewerEngine = { .webKit }

    /// How the viewer shows `url` in `engine`; nil when the system's app opens it.
    static func viewerKind(of url: URL, engine: CoreFileViewerEngine) -> CoreFileViewerKind? {
        coreFileViewerKind(fileName: url.lastPathComponent, engine: engine)
    }

    /// Opens `url`, a finished download, from a list of `files`: the viewer goes through
    /// those of them it shows, and a link the file follows goes to `openLink`.
    static func open(_ url: URL, among files: [URL], in window: NSWindow?, openLink: ((URL) -> Void)? = nil) {
        guard FileManager.default.fileExists(atPath: url.path) else { return }
        let engine = engine()
        guard viewerKind(of: url, engine: engine) != nil,
              let window = window ?? NSApp.mainWindow ?? NSApp.keyWindow
        else {
            openWithSystem(url)
            return
        }
        let shown = viewerFiles(files, selecting: url, engine: engine)
        BrowserDownloadViewer.show(shown.files, selecting: shown.index, over: window, openLink: openLink)
    }

    /// The files of `files` the viewer shows in `engine`, in order, and where `url` is among them.
    static func viewerFiles(
        _ files: [URL],
        selecting url: URL,
        engine: CoreFileViewerEngine,
    ) -> (files: [URL], index: Int) {
        let indexes = coreFileViewerFiles(names: files.map(\.lastPathComponent), engine: engine)
        var shown = indexes.map { files[Int($0)] }
        guard let index = shown.firstIndex(of: url) else {
            shown.append(url)
            return (shown, shown.count - 1)
        }
        return (shown, index)
    }

    /// Opens a download in the app the system has for it. With `OPENARC_SYSTEM_OPEN_LOG`
    /// naming a file, as the checks run the app, nothing opens: the path is added to that
    /// file as a line.
    static func openWithSystem(_ url: URL, workspace: NSWorkspace = .shared) {
        if let log = ProcessInfo.processInfo.environment["OPENARC_SYSTEM_OPEN_LOG"], !log.isEmpty {
            let line = Data((url.path + "\n").utf8)
            if let handle = FileHandle(forWritingAtPath: log) {
                handle.seekToEndOfFile()
                handle.write(line)
                try? handle.close()
            } else {
                FileManager.default.createFile(atPath: log, contents: line)
            }
            return
        }
        workspace.open(url)
    }
}

// MARK: - BrowserDownloadSpacePreview

/// Space previews a finished download in Quick Look while the pointer rests on its row
/// in the tray or the Library, as Finder's Space does. A key monitor takes Space before
/// the page or a field sees it, only while such a row is under the pointer.
@MainActor final class BrowserDownloadSpacePreview {
    private struct Armed {
        let url: URL
        let files: [URL]
        weak var row: NSView?
    }

    static let shared = BrowserDownloadSpacePreview()

    private var armed: Armed?
    private var monitor: Any?

    /// The file Space previews now.
    var url: URL? { armed?.url }

    /// Whether a key event is the Space that previews the armed file.
    static func isPreviewKey(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) -> Bool {
        keyCode == 49 && modifiers.intersection([.command, .control, .option, .shift]).isEmpty
    }

    /// The pointer came onto `row`, showing `url` among `files`, or left it.
    func hover(_ url: URL, among files: [URL], row: NSView, hovered: Bool) {
        if hovered {
            armed = Armed(url: url, files: files, row: row)
            installMonitor()
        } else if armed?.row === row {
            armed = nil
        }
    }

    /// Previews the armed file when its row still shows; false otherwise.
    @discardableResult func previewArmed() -> Bool {
        guard let armed, let row = armed.row, row.window?.isVisible == true, !row.isHiddenOrHasHiddenAncestor else {
            armed = nil
            return false
        }
        let files = armed.files.contains(armed.url) ? armed.files : [armed.url]
        BrowserDownloadPreview.shared.show(files, selecting: armed.url)
        return true
    }

    private func installMonitor() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let taken = MainActor.assumeIsolated {
                let preview = BrowserDownloadSpacePreview.shared
                guard preview.armed != nil,
                      Self.isPreviewKey(keyCode: event.keyCode, modifiers: event.modifierFlags),
                      QLPreviewPanel.sharedPreviewPanelExists() == false || QLPreviewPanel.shared()?.isVisible != true
                else { return false }
                // A held Space previews once.
                return event.isARepeat || preview.previewArmed()
            }
            return taken ? nil : event
        }
    }
}
