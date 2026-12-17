// BrowserAgentSnapshot.swift

import Foundation

// MARK: - BrowserAgentSnapshot

/// Turns the page's accessibility tree into the short outline an agent reads, with
/// a ref on everything it can act on. Refs stay valid for the page they came from.
/// The Rust core builds the outline and the page scripts (`Core/openarc-core/src/agent.rs`).
enum BrowserAgentSnapshot {
    static let maximumLength = Int(coreAgentMaximumLength())

    /// Presses an element `count` times with the events a person's click sends, for a page that is not drawn.
    static let clickScript = coreAgentClickScript()

    static let removeLabelsScript = coreAgentRemoveLabelsScript()

    /// `refs` keeps a page's refs between snapshots, from DOM node to name.
    static func outline(
        fromAXTree tree: [String: Any],
        interactiveOnly: Bool,
        refs: inout [Int: String],
    ) -> String {
        outline(fromAXTree: tree, interactiveOnly: interactiveOnly, refs: &refs, scope: nil, frames: [:]) ?? ""
    }

    /// The outline of the element with DOM node `scope`, or the whole page; nil when that element has no
    /// accessibility node. `frames` holds the trees of child frames by their frame element's DOM node, and
    /// each is shown under its frame.
    static func outline(
        fromAXTree tree: [String: Any],
        interactiveOnly: Bool,
        refs: inout [Int: String],
        scope: Int?,
        frames: [Int: [String: Any]],
    ) -> String? {
        outline(
            tree: coreTree(tree),
            frames: frames.mapValues(coreTree),
            interactiveOnly: interactiveOnly,
            refs: &refs,
            scope: scope,
        )
    }

    /// The same, for trees read straight from DevTools' answers.
    static func outline(
        tree: CoreAgentTree,
        frames: [Int: CoreAgentTree],
        interactiveOnly: Bool,
        refs: inout [Int: String],
        scope: Int?,
        maskedNodes: [Int64]? = [],
    ) -> String? {
        guard let outline = coreAgentOutline(
            tree: tree,
            frames: frames.map { CoreAgentFrame(element: Int64($0.key), tree: $0.value) },
            interactiveOnly: interactiveOnly,
            refs: refs.map { CoreAgentRef(node: Int64($0.key), name: $0.value) },
            scope: scope.map(Int64.init),
            maskedNodes: maskedNodes,
        ) else { return nil }
        refs = Dictionary(outline.refs.map { (Int($0.node), $0.name) }) { $1 }
        return outline.text
    }

    /// The lines that changed between two outlines: `+` for new ones, `-` for gone ones, each under
    /// the nearest unchanged line above it for context.
    static func diff(from old: String, to new: String) -> String {
        coreAgentDiff(oldText: old, newText: new)
    }

    /// Draws each box from a JSON list of `{ref, x, y, width, height}` in viewport coordinates.
    static func showLabelsScript(boxesJSON: String) -> String {
        coreAgentShowLabelsScript(boxesJson: boxesJSON)
    }

    /// The same outline from the page's own DOM, for an engine without DevTools' accessibility tree (WebKit,
    /// Ladybird). The page keeps the elements by ref in `window[storeKey]`, so refs last as long as its document.
    /// `root` is a script expression for the element a scoped snapshot starts at.
    static func pageOutlineScript(storeKey: String, interactiveOnly: Bool, root: String? = nil) -> String {
        coreAgentPageOutlineScript(storeKey: storeKey, interactiveOnly: interactiveOnly, root: root)
    }

    /// A key for Input.dispatchKeyEvent, by the names people and agents use.
    static func keyEvent(named name: String) -> (key: String, code: String, virtualCode: Int, text: String?)? {
        coreAgentKey(name: name).map { ($0.key, $0.code, Int($0.virtualCode), $0.text) }
    }

    private static func coreTree(_ tree: [String: Any]) -> CoreAgentTree {
        let data = JSONSerialization.isValidJSONObject(tree) ? try? JSONSerialization.data(withJSONObject: tree) : nil
        return coreAgentTree(json: data.flatMap { String(data: $0, encoding: .utf8) } ?? "{}") ??
            coreAgentTree(json: "{}")!
    }
}
