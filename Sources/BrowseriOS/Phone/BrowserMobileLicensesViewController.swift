// BrowserMobileLicensesViewController.swift

import UIKit
import WebKit

/// The bundled credits are the source for both platforms. Keep all the original notices and links.
final class BrowserMobileLicensesViewController: UITableViewController {
    struct Notice {
        let name: String
        let html: String
    }

    private var notices = [Notice]()

    init() { super.init(style: .insetGrouped) }
    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Open Source Licenses")
        navigationItem.backButtonDisplayMode = .minimal
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 52
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "Notice")
        if let url = Bundle.main.url(forResource: "Credits", withExtension: "html"),
           let html = try? String(contentsOf: url, encoding: .utf8)
        {
            notices = Self.notices(in: html)
            if notices.isEmpty { notices = [Notice(name: "OpenArc", html: html)] }
        }
    }

    override func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int { notices.count }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "Notice", for: indexPath)
        var content = cell.defaultContentConfiguration()
        content.text = notices[indexPath.row].name
        content.textProperties.numberOfLines = 0
        content.directionalLayoutMargins.top = 15
        content.directionalLayoutMargins.bottom = 15
        cell.contentConfiguration = content
        cell.accessoryType = .disclosureIndicator
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let notice = notices[indexPath.row]
        let controller = UIViewController()
        controller.title = notice.name
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let webView = WKWebView(frame: .zero, configuration: configuration)
        webView.loadHTMLString(notice.html, baseURL: nil)
        controller.view = webView
        navigationController?.pushViewController(controller, animated: true)
    }

    static func notices(in html: String) -> [Notice] {
        guard let body = html.range(of: "<body>"), let end = html.range(of: "</body>"),
              body.upperBound <= end.lowerBound else { return [] }
        let head = html[..<body.upperBound]
        let blocks = html[body.upperBound..<end.lowerBound].components(separatedBy: "<h2>")
        var result = [Notice]()
        for (index, block) in blocks.enumerated() {
            let closing = index == 0 ? "</h1>" : "</h2>"
            guard let heading = block.range(of: closing) else { return [] }
            let name = index == 0 ? "OpenArc" : String(block[..<heading.lowerBound])
            result.append(Notice(name: name, html: "\(head)\(block[heading.upperBound...])</body></html>"))
        }
        return result.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }
}
