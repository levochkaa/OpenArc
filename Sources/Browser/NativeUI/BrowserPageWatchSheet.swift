// BrowserPageWatchSheet.swift

import AppKit

// MARK: - BrowserPageWatchSheet

/// Notify Me: a sheet over the window that asks what to look for on the page
/// and how often, or shows the page's watch with Stop Notifying.
@MainActor final class BrowserPageWatchSheet: NSViewController, NSTextFieldDelegate {
    // MARK: Private

    private let urlString: String
    private let pageTitle: String
    private let existing: BrowserPageWatch?
    private let conditionField = NSTextField()
    private let frequency = BrowserActionPopUpButton(titles: BrowserPageWatch.Frequency.allCases.map(\.title))
    private let timePicker = NSDatePicker()
    private let timeRow = NSStackView()
    private let schedule = BrowserNativeControls.label("", size: 11, color: .secondaryLabelColor)
    private lazy var done = BrowserActionButton(BrowserStrings.pageWatchDone) { [weak self] in self?.save() }

    private var selectedFrequency: BrowserPageWatch.Frequency {
        BrowserPageWatch.Frequency.allCases[max(frequency.indexOfSelectedItem, 0)]
    }

    private var draft: BrowserPageWatch {
        BrowserPageWatch(
            id: existing?.id ?? UUID().uuidString,
            urlString: urlString,
            title: pageTitle.isEmpty ? urlString : pageTitle,
            condition: conditionField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines),
            frequency: selectedFrequency,
            dailyMinute: Self.minuteOfDay(timePicker.dateValue),
            createdAt: existing?.createdAt ?? Date(),
            lastChecked: existing?.lastChecked,
            lastText: existing?.lastText,
            lastNotified: existing?.lastNotified,
        )
    }

    init(urlString: String, title: String) {
        self.urlString = urlString
        self.pageTitle = title
        self.existing = BrowserPageWatchStore.shared.watch(forURLString: urlString)
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func loadView() {
        let bell =
            NSImageView(image: NSImage(systemSymbolName: "bell.badge", accessibilityDescription: nil) ?? NSImage())
        bell.symbolConfiguration = .init(pointSize: 30, weight: .regular)
        bell.contentTintColor = .controlAccentColor
        let heading = BrowserNativeControls.label(BrowserStrings.pageWatchTitle, size: 17, weight: .bold)
        let intro = BrowserNativeControls.label(
            BrowserStrings.pageWatchIntro,
            color: .secondaryLabelColor,
            wraps: true,
        )
        let question = BrowserNativeControls.label(BrowserStrings.pageWatchQuestion, weight: .semibold)
        conditionField.placeholderString = BrowserStrings.pageWatchPlaceholder
        conditionField.stringValue = existing?.condition ?? ""
        conditionField.delegate = self
        conditionField.setAccessibilityIdentifier("browser.page-watch.condition")

        let current = existing?.frequency ?? .daily
        frequency.selectItem(at: BrowserPageWatch.Frequency.allCases.firstIndex(of: current) ?? 2)
        frequency.onChange = { [weak self] _ in self?.refresh() }
        let frequencyRow = BrowserNativeControls.stack(
            [BrowserNativeControls.label(BrowserStrings.pageWatchFrequency), NSView(), frequency],
            orientation: .horizontal,
            spacing: 8,
        )
        timePicker.datePickerElements = [.hourMinute]
        timePicker.datePickerStyle = .textFieldAndStepper
        let minute = existing?.dailyMinute ?? Self.minuteOfDay(Date().addingTimeInterval(60))
        timePicker.dateValue = Calendar.current.date(
            bySettingHour: minute / 60, minute: minute % 60, second: 0, of: Date(),
        ) ?? Date()
        timePicker.target = self
        timePicker.action = #selector(timeChanged)
        for view in [BrowserNativeControls.label(BrowserStrings.pageWatchTime), NSView(), timePicker] {
            timeRow.addArrangedSubview(view)
        }
        timeRow.orientation = .horizontal
        timeRow.spacing = 8

        var notes = [NSView]()
        if !BrowserIntelligence.currentAvailability().isAvailable {
            notes.append(BrowserNativeControls.label(
                BrowserStrings.pageWatchWithoutIntelligence,
                size: 11,
                color: .secondaryLabelColor,
                wraps: true,
            ))
        }

        let cancel = BrowserActionButton(BrowserStrings.pageWatchCancel) { [weak self] in self?.close() }
        cancel.keyEquivalent = "\u{1b}"
        done.keyEquivalent = "\r"
        var buttons: [NSView] = [NSView(), cancel, done]
        if let existing {
            let stop = BrowserActionButton(BrowserStrings.pageWatchStop) { [weak self] in
                BrowserPageWatchStore.shared.remove(id: existing.id)
                self?.close()
            }
            buttons.insert(stop, at: 0)
        }
        let buttonRow = BrowserNativeControls.stack(buttons, orientation: .horizontal, spacing: 8)

        let stack = BrowserNativeControls.stack(
            [bell, heading, intro, question, conditionField, frequencyRow, timeRow, schedule] + notes + [buttonRow],
            spacing: 10,
        )
        stack.setCustomSpacing(4, after: heading)
        stack.setCustomSpacing(16, after: intro)
        stack.setCustomSpacing(6, after: question)
        stack.setCustomSpacing(16, after: schedule)
        stack.edgeInsets = NSEdgeInsets(top: 22, left: 22, bottom: 18, right: 22)
        for view in [intro, conditionField, frequencyRow, timeRow, schedule, buttonRow] + notes {
            view.translatesAutoresizingMaskIntoConstraints = false
            view.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -44).isActive = true
        }
        stack.translatesAutoresizingMaskIntoConstraints = false
        stack.widthAnchor.constraint(equalToConstant: 380).isActive = true
        view = stack
        refresh()
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        view.window?.makeFirstResponder(conditionField)
    }

    // MARK: Internal

    static func present(urlString: String, title: String, in window: NSWindow) {
        let controller = BrowserPageWatchSheet(urlString: urlString, title: title)
        let sheet = NSWindow(contentViewController: controller)
        sheet.styleMask = [.titled]
        sheet.title = BrowserStrings.pageWatchTitle
        window.beginSheet(sheet)
    }

    private static func minuteOfDay(_ date: Date) -> Int {
        let components = Calendar.current.dateComponents([.hour, .minute], from: date)
        return (components.hour ?? 0) * 60 + (components.minute ?? 0)
    }

    func controlTextDidChange(_: Notification) { refresh() }

    @objc private func timeChanged() { refresh() }

    private func refresh() {
        timeRow.isHidden = selectedFrequency != .daily
        schedule.stringValue = draft.scheduleDescription()
        done.isEnabled = !conditionField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private func save() {
        let watch = draft
        guard !watch.condition.isEmpty else { return }
        BrowserPageWatchStore.shared.save(watch)
        // Asks for notifications now, while the person is here, and reads the page as it is today.
        BrowserNotificationAuthorization.request { _ in }
        if watch.lastText == nil {
            BrowserPageWatchChecker.shared.check(watch)
        }
        close()
    }

    private func close() {
        guard let sheet = view.window else { return }
        sheet.sheetParent?.endSheet(sheet)
    }
}
