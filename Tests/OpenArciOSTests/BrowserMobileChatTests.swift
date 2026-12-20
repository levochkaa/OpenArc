// BrowserMobileChatTests.swift

import Foundation
import Testing
import WebKit

@Test func mobileChatFormatsMixedMarkdown() {
    let html = BrowserMobileChatMarkup.render("""
    ## Heading
    A **bold** [link](https://example.org) and `a < b`.

    - One
    - Two

    | A | B |
    |---|---|
    | 1 | 2 |
    """)
    #expect(html.contains("<h2>Heading</h2>"))
    #expect(html.contains("<strong>bold</strong>"))
    #expect(html.contains("<a href=\"https://example.org\">link</a>"))
    #expect(html.contains("<code>a &lt; b</code>"))
    #expect(html.contains("<ul><li><p>One</p></li><li><p>Two</p></li></ul>"))
    #expect(html.contains("<table><thead>"))
}

@Test func mobileChatDistinguishesSourceFromRenderedHTML() {
    let sample = "<b>Example</b>"
    let html = BrowserMobileChatMarkup.render("""
    \(sample)

    ```html-preview
    \(sample)
    ```
    """)
    #expect(html.contains(sample))
    #expect(html.contains("<pre><code data-language=\"html-preview\">&lt;b&gt;Example&lt;/b&gt;"))
    #expect(!BrowserMobileChatMarkup.render("[click](file:///test)").contains("href"))
}

@MainActor @Test func mobileChatRendersOnlyStaticContentAndKeepsContext() async throws {
    let chat = BrowserMobileChatViewController(question: "<i>Question</i>")
    var requests = [[String]]()
    chat.respond = { messages, _, update in
        requests.append(messages.map(\.content))
        if messages.count == 1 {
            update("**First answer**")
        } else {
            update("""
            ```html-preview
            <div onclick="test()"><b>Example</b><script>test()</script><iframe></iframe></div>
            ```
            """)
        }
    }
    chat.loadViewIfNeeded()
    let view = try #require(chat.view.subviews.compactMap { $0 as? WKWebView }.first)
    let composer = try #require(chat.view.subviews.compactMap { $0 as? BrowserMobileChatComposer }.first)
    for _ in 0..<100 where composer.responding {
        try await Task.sleep(for: .milliseconds(20))
    }
    composer.onSend?("Continue")
    let script = """
    document.querySelector('.preview b')?.textContent === 'Example'
        && !document.querySelector('script, iframe, [onclick], .question i')
        && document.querySelector('article strong')?.textContent === 'First answer'
        && document.querySelectorAll('.retry').length === 1
    """
    for _ in 0..<150 {
        if await (try? view.evaluateJavaScript(script)) as? Bool == true { break }
        try await Task.sleep(for: .milliseconds(50))
    }
    #expect(try await view.evaluateJavaScript(script) as? Bool == true)
    #expect(requests.last == ["<i>Question</i>", "**First answer**", "Continue"])
}
