// BrowserMobileDownloadToasts.swift

import UIKit

// MARK: - BrowserMobileDownloadToasts

/// Download toasts above the bar: one row per download started from this
/// window, the newest on top, in one violet pill. They stay until closed;
/// a tap opens the downloads, the cross cancels a transfer still running
/// and lets the toast go.
@MainActor final class BrowserMobileDownloadToasts: UIView {
    // MARK: Internal

    static let rowHeight: CGFloat = 51
    static let maxWidth: CGFloat = 362

    var onOpen: ((UUID) -> Void)?
    var onClose: ((UUID) -> Void)?

    /// The downloads shown, newest first.
    private(set) var downloads = [BrowserMobileDownload]()

    // MARK: Private

    private let pill = UIView()
    private let gradient = CAGradientLayer()
    private var rows = [Row]()
    private var separators = [UIView]()

    var contentHeight: CGFloat { CGFloat(rows.count) * Self.rowHeight }

    override init(frame: CGRect) {
        super.init(frame: frame)
        layer.shadowColor = UIColor(red: 0.35, green: 0.36, blue: 1, alpha: 1).cgColor
        layer.shadowOpacity = 0.35
        layer.shadowRadius = 14
        layer.shadowOffset = CGSize(width: 0, height: 4)
        pill.layer.cornerRadius = 16
        pill.layer.cornerCurve = .continuous
        pill.clipsToBounds = true
        gradient.colors = [
            UIColor(red: 91 / 255, green: 99 / 255, blue: 1, alpha: 1).cgColor,
            UIColor(red: 59 / 255, green: 56 / 255, blue: 214 / 255, alpha: 1).cgColor,
        ]
        pill.layer.addSublayer(gradient)
        addSubview(pill)
        isHidden = true
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        pill.frame = bounds
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        gradient.frame = pill.bounds
        CATransaction.commit()
        layer.shadowPath = UIBezierPath(roundedRect: bounds, cornerRadius: 16).cgPath
        for (index, row) in rows.enumerated() {
            row.frame = CGRect(x: 0, y: CGFloat(index) * Self.rowHeight, width: bounds.width, height: Self.rowHeight)
        }
        let hairline = 1 / max(traitCollection.displayScale, 1)
        for (index, separator) in separators.enumerated() {
            separator.frame = CGRect(
                x: 42, y: CGFloat(index + 1) * Self.rowHeight - hairline / 2, width: bounds.width - 42,
                height: hairline,
            )
        }
    }

    /// What a toast's second line says about `download`.
    static func subtitle(for download: BrowserMobileDownload) -> String {
        switch download.status {
        case .completed,
             .saving:
            return String(localized: "downloads.toast.open", table: "Mobile")
        case .cancelled:
            return String(localized: "downloads.toast.cancelled", table: "Mobile")
        case .failed:
            return download.error ?? String(localized: "downloads.error.transfer", table: "Mobile")
        case .downloading:
            let received = ByteCountFormatter.string(fromByteCount: download.receivedBytes, countStyle: .file)
            guard let total = download.totalBytes else { return received }
            return String(
                format: String(localized: "downloads.toast.progress", table: "Mobile"), received,
                ByteCountFormatter.string(fromByteCount: total, countStyle: .file),
            )
        }
    }

    /// Shows `downloads`, newest first; rows appear and go at once.
    func show(_ downloads: [BrowserMobileDownload]) {
        guard downloads != self.downloads else { return }
        self.downloads = downloads
        while rows.count < downloads.count {
            let row = Row()
            row.open.addAction(UIAction { [weak self, weak row] _ in
                guard let id = row?.id else { return }
                self?.onOpen?(id)
            }, for: .touchUpInside)
            row.close.addAction(UIAction { [weak self, weak row] _ in
                guard let id = row?.id else { return }
                self?.onClose?(id)
            }, for: .touchUpInside)
            pill.addSubview(row)
            rows.append(row)
        }
        while rows.count > downloads.count {
            rows.removeLast().removeFromSuperview()
        }
        while separators.count < max(downloads.count - 1, 0) {
            let separator = UIView()
            separator.backgroundColor = UIColor(white: 1, alpha: 0.18)
            pill.addSubview(separator)
            separators.append(separator)
        }
        while separators.count > max(downloads.count - 1, 0) {
            separators.removeLast().removeFromSuperview()
        }
        for (row, download) in zip(rows, downloads) {
            row.configure(download)
        }
        isHidden = downloads.isEmpty
        setNeedsLayout()
    }
}

// MARK: BrowserMobileDownloadToasts.Row

extension BrowserMobileDownloadToasts {
    /// One download: a mark, its file name over its state, and a cross.
    final class Row: UIView {
        // MARK: Internal

        let open = UIControl()
        let close = UIButton(type: .custom)
        private(set) var id: UUID?

        // MARK: Private

        private let mark = UIImageView()
        private let title = UILabel()
        private let subtitle = UILabel()

        override init(frame: CGRect) {
            super.init(frame: frame)
            mark.tintColor = UIColor(white: 1, alpha: 0.7)
            mark.contentMode = .scaleAspectFit
            title.font = .systemFont(ofSize: 17, weight: .semibold)
            title.textColor = .white
            title.lineBreakMode = .byTruncatingMiddle
            subtitle.font = .systemFont(ofSize: 15)
            subtitle.textColor = UIColor(white: 1, alpha: 0.6)
            close.backgroundColor = UIColor(white: 1, alpha: 0.15)
            close.layer.cornerRadius = 10
            close.layer.cornerCurve = .continuous
            close.setImage(
                UIImage(
                    systemName: "xmark",
                    withConfiguration: UIImage.SymbolConfiguration(pointSize: 17, weight: .bold),
                ),
                for: .normal,
            )
            close.tintColor = .white
            close.accessibilityLabel = String(localized: "Close", table: "Mobile")
            open.isAccessibilityElement = true
            open.accessibilityTraits = .button
            for view in [open, mark, title, subtitle, close] as [UIView] {
                addSubview(view)
            }
            for view in [mark, title, subtitle] {
                view.isUserInteractionEnabled = false
            }
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

        override func layoutSubviews() {
            super.layoutSubviews()
            open.frame = bounds
            mark.frame = CGRect(x: 16, y: (bounds.height - 20) / 2, width: 20, height: 20)
            close.frame = CGRect(x: bounds.width - 8 - 36, y: (bounds.height - 36) / 2, width: 36, height: 36)
            let textWidth = close.frame.minX - 8 - 42
            title.frame = CGRect(x: 42, y: 7, width: textWidth, height: 21)
            subtitle.frame = CGRect(x: 42, y: 27, width: textWidth, height: 18)
        }

        func configure(_ download: BrowserMobileDownload) {
            id = download.id
            mark.image = UIImage(
                systemName: download.status == .downloading ? "arrow.down.circle.fill" : "checkmark.circle.fill",
            )
            title.text = download.filename
            subtitle.text = BrowserMobileDownloadToasts.subtitle(for: download)
            open.accessibilityLabel = "\(download.filename), \(subtitle.text ?? "")"
        }
    }
}
