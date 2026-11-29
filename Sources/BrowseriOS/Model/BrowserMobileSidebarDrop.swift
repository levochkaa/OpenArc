// BrowserMobileSidebarDrop.swift

import Foundation

/// A drag captures identities and containers from the rendered tree. Planning
/// checks those tokens against the latest document; UIKit owns document/scene
/// identity and never turns a stale row index into a different target.
///
/// The rules run in the Rust core (`sidebar_drop`, docs/rust-core.md).
enum BrowserMobileSidebarDrop {
    enum Position: Equatable {
        case before, after, inside

        // MARK: Fileprivate

        fileprivate var core: CoreDropPosition {
            switch self {
            case .before: .before
            case .after: .after
            case .inside: .inside
            }
        }
    }

    struct Source: Equatable {
        // MARK: Fileprivate

        fileprivate let core: CoreDropSource

        // MARK: Internal

        var items: [BrowserSyncEntityReference] { core.items.map { BrowserSyncEntityReference($0.item) } }
    }

    struct Target: Equatable {
        // MARK: Fileprivate

        fileprivate let core: CoreDropTarget

        // MARK: Internal

        var destination: BrowserSyncFolderDestination { BrowserSyncFolderDestination(core.destination) }
    }

    struct Plan: Equatable {
        let items: [BrowserSyncEntityReference]
        let destination: BrowserSyncFolderDestination
        let before: BrowserSyncEntityReference?
        let after: BrowserSyncEntityReference?
    }

    // MARK: Private

    private static var defaultSpaceTitle: String { BrowserSyncOutboxProjection.defaultSpaceTitle }

    static func source(
        item: BrowserSyncEntityReference, in snapshot: BrowserTabSessionSnapshot,
    ) -> Source? {
        source(items: [item], in: snapshot)
    }

    /// Input order is the rendered sidebar order supplied by UIKit, not the
    /// sequence in which checkboxes were selected. Descendants of a selected
    /// folder travel with that root and do not become independent move items.
    static func source(
        items: [BrowserSyncEntityReference], in snapshot: BrowserTabSessionSnapshot,
    ) -> Source? {
        coreSidebarDropSource(
            items: items.map(\.core), snapshot: snapshot.core, defaultSpaceTitle: defaultSpaceTitle,
        ).map(Source.init)
    }

    /// Adding cannot replace a native item already supplied to UIKit. Preserve
    /// all captured containers and reject any normalization that removes a root.
    static func extending(
        source: Source, adding: Source, orderedItems: [BrowserSyncEntityReference],
        in snapshot: BrowserTabSessionSnapshot,
    ) -> Source? {
        coreSidebarDropExtending(
            source: source.core, adding: adding.core, orderedItems: orderedItems.map(\.core),
            snapshot: snapshot.core, defaultSpaceTitle: defaultSpaceTitle,
        ).map(Source.init)
    }

    static func target(
        relativeTo item: BrowserSyncEntityReference, position: Position, in snapshot: BrowserTabSessionSnapshot,
    ) -> Target? {
        coreSidebarDropTarget(
            item: item.core, position: position.core, snapshot: snapshot.core, defaultSpaceTitle: defaultSpaceTitle,
        ).map(Target.init)
    }

    static func rootTarget(spaceID: String, placement: BrowserTabPlacement) -> Target {
        Target(core: CoreDropTarget(
            destination: .tabs(spaceId: spaceID, placement: placement.core, pinnedFolderId: nil),
            reference: nil, position: nil,
        ))
    }

    static func canExpandFolder(
        source: Source, target: Target, in snapshot: BrowserTabSessionSnapshot,
    ) -> Bool {
        coreSidebarDropCanExpandFolder(
            source: source.core, target: target.core, snapshot: snapshot.core, defaultSpaceTitle: defaultSpaceTitle,
        )
    }

    static func plan(
        source: Source, target: Target, in snapshot: BrowserTabSessionSnapshot,
    ) -> Plan? {
        coreSidebarDropPlan(
            source: source.core, target: target.core, snapshot: snapshot.core, defaultSpaceTitle: defaultSpaceTitle,
        ).map { plan in
            Plan(
                items: plan.items.map(BrowserSyncEntityReference.init),
                destination: BrowserSyncFolderDestination(plan.destination),
                before: plan.before.map(BrowserSyncEntityReference.init),
                after: plan.after.map(BrowserSyncEntityReference.init),
            )
        }
    }
}
