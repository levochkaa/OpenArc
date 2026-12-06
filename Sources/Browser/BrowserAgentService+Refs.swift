// BrowserAgentService+Refs.swift

import Foundation

// MARK: - Refs

/// A ref lasts as long as the document its snapshot read, through hash and history changes, and names one element:
/// before anything acts on it, the service checks the element is still in the page and still the control the
/// snapshot showed.
extension BrowserAgentService {
    /// The document a page shows now: `performance.timeOrigin` is new with every document, the address is not.
    func documentID(_ model: BrowserChromeModel, _ tab: BrowserChromeModel.Tab) async -> String {
        if let origin = try? await run(model, tab.id, script: "performance.timeOrigin") as? Double {
            return String(origin)
        }
        return tab.urlString
    }

    /// The node of the placeholder ref that carries numbering over to a new document; no DOM node has it.
    static let numberingNode = -1

    /// Moves a tab's refs to its earlier documents, when it shows a new one.
    func retire(_ tabID: String) {
        retiredRefs[tabID, default: []].formUnion(refLabels[tabID].map { Array($0.keys) } ?? [])
        refLabels[tabID] = nil
    }

    func refNode(
        _ ref: String,
        _ model: BrowserChromeModel,
        _ tab: BrowserChromeModel.Tab,
        reading: Bool,
    ) async throws -> [String: Any] {
        let name = ref.hasPrefix("@") ? String(ref.dropFirst()) : ref
        let label = refLabels[tab.id]?[name]
        let seen = label.map { " (it was \($0.role)\($0.name.isEmpty ? "" : " \"\($0.name)\""))" } ?? ""
        let document = await documentID(model, tab)
        let isEarlier = retiredRefs[tab.id]?.contains(name) == true
        let earlier = BrowserAgentError(
            "\(ref) is from an earlier page: the tab loaded a new document since that snapshot. Take a fresh "
                + "snapshot (`snapshot -i`).",
        )
        let gone = BrowserAgentError("\(ref) is gone from the page\(seen). Take a fresh snapshot (`snapshot -i`).")
        if let known = refsByTab[tab.id], let backendID = known.refs
            .first(where: {
                $0.value == name && $0.key != Self.numberingNode
            })?.key
        {
            guard known.document == document else { throw earlier }
            _ = try await devTools(model, tab.id, "DOM.enable")
            let node: [String: Any] = ["backendNodeId": backendID]
            // One call tells both: a node out of the page has no accessibility node, and one that has shows its
            // role and name now. An engine that answers nothing useful is taken at its word.
            let answer = try? await devTools(model, tab.id, "Accessibility.getPartialAXTree", [
                "backendNodeId": backendID, "fetchRelatives": false,
            ])
            guard let answer else {
                if reading, let label, let healed = try await heal(label, model, tab) { return healed }
                throw gone
            }
            let current = (answer["nodes"] as? [[String: Any]])?.first
            // A node taken out of the page keeps an accessibility node, ignored, with no role.
            if current?["ignored"] as? Bool == true {
                if reading, let label, let healed = try await heal(label, model, tab) { return healed }
                throw gone
            }
            if let current, let label {
                let role = (current["role"] as? [String: Any])?["value"] as? String ?? ""
                let now = (current["name"] as? [String: Any])?["value"] as? String ?? ""
                if coreAgentRefDrifted(roleWas: label.role, nameWas: label.name, roleNow: role, nameNow: now) {
                    if reading, let healed = try await heal(label, model, tab) { return healed }
                    throw BrowserAgentError(
                        "\(ref) is now \(role)\(now.isEmpty ? "" : " \"\(now)\""), not the \(label.role)"
                            + "\(label.name.isEmpty ? "" : " \"\(label.name)\"") of your snapshot, so nothing was "
                            + "done. Take a fresh snapshot (`snapshot -i`).",
                    )
                }
            }
            return node
        }
        if isEarlier { throw earlier }
        let unknown = BrowserAgentError("No \(ref) on this page. Take a snapshot first (`snapshot -i`).")
        guard let page = scriptRefTabs[tab.id], let literal = Self.javaScriptLiteral(name),
              let store = Self.javaScriptLiteral(scriptRefsKey)
        else { throw unknown }
        guard page == document else { throw earlier }
        // The page keeps the element itself, so it can't become another one; it can only leave the page.
        return [
            Self.scriptNodeKey: "((e) => e && e.isConnected ? e : null)(window[\(store)]?.byRef.get(\(literal)))",
            // A ref no snapshot showed is unknown rather than gone.
            Self.scriptNodeMissingKey: label == nil ? unknown.message : gone.message,
        ]
    }

    /// The control a read meant, found again after the page redrew it: the one element with the label's role and
    /// name in a fresh outline, or nothing when none or several match.
    private func heal(
        _ label: CoreAgentRefLabel,
        _ model: BrowserChromeModel,
        _ tab: BrowserChromeModel.Tab,
    ) async throws -> [String: Any]? {
        let fresh = try await outline(["tab": tab.id, "interactive": true], model, tab).outline
        let matches = coreAgentRefLabels(outline: fresh).filter { $0.role == label.role && $0.name == label.name }
        guard matches.count == 1, let match = matches.first, match.reference != label.reference else { return nil }
        return try await refNode("@" + match.reference, model, tab, reading: false)
    }
}
