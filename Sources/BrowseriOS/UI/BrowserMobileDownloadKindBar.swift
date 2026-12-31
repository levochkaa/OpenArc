// BrowserMobileDownloadKindBar.swift

import UIKit

// MARK: - BrowserMobileDownloadKindBar

/// Over the downloads: All, then a button for each kind in the list, once there are two. It scrolls sideways.
@MainActor final class BrowserMobileDownloadKindBar: UIScrollView {
    // MARK: Private

    private static let all: [(
        kind: CoreMobileDownloadKind, id: String, title: String, table: String?, symbol: String, color: UIColor,
    )] = [
        (.app, "app", "Apps", "Mobile", "square.grid.2x2.fill", .systemGreen),
        (.image, "image", "browser.library.filter_images", nil, "photo.fill", .systemTeal),
        (.video, "video", "Videos", "Mobile", "film.fill", .systemIndigo),
        (.audio, "audio", "browser.library.download_kind.audio", nil, "music.note", .systemPink),
        (.pdf, "pdf", "PDFs", "Mobile", "doc.richtext.fill", .systemRed),
        (.document, "document", "browser.library.filter_documents", nil, "doc.text.fill", .systemBlue),
        (.other, "other", "Other", "Mobile", "doc.zipper", .systemOrange),
    ]

    // MARK: Internal

    var onChoose: ((CoreMobileDownloadKind?) -> Void)?

    private let row = UIStackView()
    private var kinds = Set<CoreMobileDownloadKind>()
    private var chips = [(kind: CoreMobileDownloadKind?, button: UIButton)]()

    override init(frame: CGRect) {
        super.init(frame: frame)
        isHidden = true
        showsHorizontalScrollIndicator = false
        alwaysBounceVertical = false
        row.spacing = 8
        row.isLayoutMarginsRelativeArrangement = true
        row.directionalLayoutMargins = .init(top: 0, leading: 20, bottom: 8, trailing: 20)
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: contentLayoutGuide.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: contentLayoutGuide.trailingAnchor),
            row.topAnchor.constraint(equalTo: contentLayoutGuide.topAnchor),
            row.bottomAnchor.constraint(equalTo: contentLayoutGuide.bottomAnchor),
            row.heightAnchor.constraint(equalTo: frameLayoutGuide.heightAnchor),
        ])
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    private static func localized(_ key: String, _ table: String?) -> String {
        BrowserAppLanguage.localized(key, tableName: table, comment: "A kind of downloaded files")
    }

    func show(_ kinds: Set<CoreMobileDownloadKind>, chosen: CoreMobileDownloadKind?) {
        isHidden = kinds.count < 2
        if kinds != self.kinds {
            self.kinds = kinds
            chips.forEach { $0.button.removeFromSuperview() }
            chips = [(nil, chip(nil, id: "all", title: Self.localized("browser.library.filter_all", nil)))]
            chips += Self.all.filter { kinds.contains($0.kind) }.map { look in
                let image = UIImage(systemName: look.symbol)?.withTintColor(look.color, renderingMode: .alwaysOriginal)
                return (
                    look.kind,
                    chip(look.kind, id: look.id, title: Self.localized(look.title, look.table), image: image),
                )
            }
            chips.forEach { row.addArrangedSubview($0.button) }
        }
        for (kind, button) in chips where button.isSelected != (kind == chosen) {
            button.isSelected = kind == chosen
        }
    }

    private func chip(_ kind: CoreMobileDownloadKind?, id: String, title: String, image: UIImage? = nil) -> UIButton {
        var look = UIButton.Configuration.filled()
        look.title = title
        look.image = image
        look.imagePadding = 6
        look.cornerStyle = .capsule
        look.preferredSymbolConfigurationForImage = .init(pointSize: 14)
        // A finger gets 44 points, the eye fewer.
        look.background.backgroundInsets = .init(top: 4, leading: 0, bottom: 4, trailing: 0)
        look.contentInsets = .init(top: 8, leading: 14, bottom: 8, trailing: 14)
        look.titleTextAttributesTransformer = .init { attributes in
            var attributes = attributes
            attributes.font = .preferredFont(forTextStyle: .subheadline)
            return attributes
        }
        let button = UIButton(configuration: look, primaryAction: UIAction { [weak self] _ in self?.onChoose?(kind) })
        button.configurationUpdateHandler = { button in
            button.configuration?.baseBackgroundColor = button.isSelected
                ? .label
                : .secondarySystemGroupedBackground
            button.configuration?.baseForegroundColor = button.isSelected ? .systemBackground : .label
        }
        button.accessibilityIdentifier = "browser.downloads.kind." + id
        button.setContentHuggingPriority(.required, for: .horizontal)
        button.setContentCompressionResistancePriority(.required, for: .horizontal)
        button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
        return button
    }
}
