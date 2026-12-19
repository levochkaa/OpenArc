// BrowserSyncCoreBridge.swift

import Foundation

// The sync projections run in the Rust core (`Core/openarc-core/src/sync`, docs/rust-core.md). The app
// keeps its own types for storage and the wire; these conversions carry them across.

// MARK: - Session

extension BrowserTabPlacement {
    init(_ core: CoreTabPlacement) {
        self =
            switch core {
            case .temporary: .temporary
            case .spacePinned: .spacePinned
            case .app: .app
            }
    }

    var core: CoreTabPlacement {
        switch self {
        case .temporary: .temporary
        case .spacePinned: .spacePinned
        case .app: .app
        }
    }
}

extension BrowserSpaceSessionSnapshot {
    init(_ core: CoreSpaceSnapshot) {
        self.init(
            id: core.id, title: core.title, systemImageName: core.systemImageName,
            isPinnedSectionCollapsed: core.isPinnedSectionCollapsed,
            selectedTabIndex: core.selectedTabIndex.map(Int.init),
            colorName: core.colorName, profileDirectory: core.profileDirectory,
        )
    }

    var core: CoreSpaceSnapshot {
        .init(
            id: id, title: title, systemImageName: systemImageName, isPinnedSectionCollapsed: isPinnedSectionCollapsed,
            selectedTabIndex: selectedTabIndex.map(Int64.init), colorName: colorName,
            profileDirectory: profileDirectory,
        )
    }
}

extension BrowserPinnedTabFolderSessionSnapshot {
    init(_ core: CoreFolderSnapshot) {
        self.init(
            id: core.id, spaceID: core.spaceId, parentFolderID: core.parentFolderId, title: core.title,
            systemImageName: core.systemImageName, isExpanded: core.isExpanded,
            pinnedSiblingRank: core.pinnedSiblingRank,
        )
    }

    var core: CoreFolderSnapshot {
        .init(
            id: id, spaceId: spaceID, parentFolderId: parentFolderID, title: title, systemImageName: systemImageName,
            isExpanded: isExpanded, pinnedSiblingRank: pinnedSiblingRank,
        )
    }
}

extension BrowserTabSessionSnapshotTab {
    init(_ core: CoreTabSnapshot) {
        self.init(
            id: core.id, urlString: core.urlString, pinnedURLString: core.pinnedUrlString,
            userTitleOverride: core.userTitleOverride, placement: .init(core.placement), spaceID: core.spaceId,
            pinnedFolderID: core.pinnedFolderId, lastActivityTimestamp: core.lastActivityTimestamp,
            pinnedSiblingRank: core.pinnedSiblingRank, pageTitle: core.pageTitle, systemImageName: core.systemImageName,
        )
    }

    var core: CoreTabSnapshot {
        .init(
            id: id, urlString: urlString, pinnedUrlString: pinnedURLString, userTitleOverride: userTitleOverride,
            placement: placement.core, spaceId: spaceID, pinnedFolderId: pinnedFolderID,
            pinnedSiblingRank: pinnedSiblingRank, lastActivityTimestamp: lastActivityTimestamp, pageTitle: pageTitle,
            systemImageName: systemImageName,
        )
    }
}

extension BrowserTabSessionSnapshot {
    /// A session at the current version.
    init(_ core: CoreSessionSnapshot) {
        self.init(
            spaces: core.spaces?.map(BrowserSpaceSessionSnapshot.init),
            pinnedTabFolders: core.pinnedTabFolders?.map(BrowserPinnedTabFolderSessionSnapshot.init),
            tabs: core.tabs.map(BrowserTabSessionSnapshotTab.init),
            splitGroups: core.splitGroups?.map(BrowserTabSplitGroupSessionSnapshot.init),
        )
    }

    var core: CoreSessionSnapshot {
        .init(
            spaces: spaces?.map(\.core), pinnedTabFolders: pinnedTabFolders?.map(\.core), tabs: tabs.map(\.core),
            splitGroups: splitGroups?.map(\.core),
        )
    }
}

extension BrowserTabSplitGroupSessionSnapshot {
    /// The core keeps groups as their initializer leaves them, so they cross without being normalized again.
    init(_ core: CoreTabSplitGroup) {
        self.id = core.id
        self.tabIDs = core.tabIds
        self.orientation = core.orientation == .vertical ? .vertical : .horizontal
        self.fractions = core.fractions
        self.focusedTabID = core.focusedTabId
        self.title = core.title
        self.systemImageName = core.systemImageName
    }

    var core: CoreTabSplitGroup {
        .init(
            id: id, tabIds: tabIDs, orientation: orientation == .vertical ? .vertical : .horizontal,
            fractions: fractions, focusedTabId: focusedTabID, title: title, systemImageName: systemImageName,
        )
    }
}

extension BrowserTabArchiveEntry {
    init(_ core: CoreTabArchiveEntry) {
        self.init(
            id: core.id, tab: .init(core.tab), archivedAt: core.archivedAt, title: core.title,
            closedBy: core.closedBy.map(BrowserTabArchiveCloseKind.init),
            group: core.group.map(BrowserTabArchiveGroup.init),
        )
    }

    var core: CoreTabArchiveEntry {
        .init(
            id: id, tab: tab.core, archivedAt: archivedAt, title: title, closedBy: closedBy?.core, group: group?.core,
        )
    }
}

extension BrowserTabArchiveCloseKind {
    init(_ core: CoreTabArchiveCloseKind) {
        self =
            switch core {
            case .manual: .manual
            case .automatic: .automatic
            case .deletedContainer: .deletedContainer
            }
    }

    var core: CoreTabArchiveCloseKind {
        switch self {
        case .manual: .manual
        case .automatic: .automatic
        case .deletedContainer: .deletedContainer
        }
    }
}

extension BrowserTabArchiveGroup {
    init(_ core: CoreTabArchiveGroup) {
        self.init(
            kind: core.kind == .space ? .space : .folder, title: core.title, systemImageName: core.systemImageName,
            space: core.space.map(BrowserSpaceSessionSnapshot.init), spaceIndex: core.spaceIndex.map(Int.init),
            folders: core.folders.map(BrowserPinnedTabFolderSessionSnapshot.init),
            tabs: core.tabs.map(BrowserTabSessionSnapshotTab.init),
            splitGroups: core.splitGroups?.map(BrowserTabSplitGroupSessionSnapshot.init),
        )
    }

    var core: CoreTabArchiveGroup {
        .init(
            kind: kind == .space ? .space : .folder, title: title, systemImageName: systemImageName,
            space: space?.core, spaceIndex: spaceIndex.map(UInt32.init), folders: folders.map(\.core),
            tabs: tabs.map(\.core), splitGroups: splitGroups?.map(\.core),
        )
    }
}

// MARK: - Canonical entities

extension BrowserSyncChange.EntityType {
    init(_ core: CoreSyncEntityType) {
        self =
            switch core {
            case .space: .space
            case .tab: .tab
            case .folder: .folder
            }
    }

    var core: CoreSyncEntityType {
        switch self {
        case .space: .space
        case .tab: .tab
        case .folder: .folder
        }
    }
}

extension BrowserSyncSpacePayload {
    init(_ core: CoreSyncSpacePayload) {
        self.init(
            title: core.title, systemImageName: core.systemImageName, rank: core.rank,
            isPinnedSectionCollapsed: core.isPinnedSectionCollapsed, selectedTabID: core.selectedTabId,
        )
    }

    var core: CoreSyncSpacePayload {
        .init(
            title: title, systemImageName: systemImageName, rank: rank,
            isPinnedSectionCollapsed: isPinnedSectionCollapsed, selectedTabId: selectedTabID,
        )
    }
}

extension BrowserSyncTabPayload {
    init(_ core: CoreSyncTabPayload) {
        self.init(
            spaceID: core.spaceId, placement: .init(core.placement), rank: core.rank, urlString: core.urlString,
            pinnedURLString: core.pinnedUrlString, title: core.title, userTitleOverride: core.userTitleOverride,
            faviconURLString: core.faviconUrlString, lastActivityAt: core.lastActivityAt,
            pinnedFolderID: core.pinnedFolderId,
        )
    }

    var core: CoreSyncTabPayload {
        .init(
            spaceId: spaceID, placement: placement.core, rank: rank, urlString: urlString,
            pinnedUrlString: pinnedURLString, title: title, userTitleOverride: userTitleOverride,
            faviconUrlString: faviconURLString, lastActivityAt: lastActivityAt, pinnedFolderId: pinnedFolderID,
        )
    }
}

extension BrowserSyncFolderPayload {
    init(_ core: CoreSyncFolderPayload) {
        self.init(
            spaceID: core.spaceId, parentFolderID: core.parentFolderId, title: core.title,
            systemImageName: core.systemImageName, rank: core.rank, isExpanded: core.isExpanded,
        )
    }

    var core: CoreSyncFolderPayload {
        .init(
            spaceId: spaceID, parentFolderId: parentFolderID, title: title, systemImageName: systemImageName,
            rank: rank, isExpanded: isExpanded,
        )
    }
}

extension BrowserSyncChange {
    init(_ core: CoreSyncChange) {
        self.init(
            entityType: .init(core.entityType), entityID: core.entityId, op: core.op == .upsert ? .upsert : .delete,
            spaceData: core.spaceData.map(BrowserSyncSpacePayload.init),
            tabData: core.tabData.map(BrowserSyncTabPayload.init),
            folderData: core.folderData.map(BrowserSyncFolderPayload.init),
        )
    }

    var core: CoreSyncChange {
        .init(
            entityType: entityType.core, entityId: entityID, op: op == .upsert ? .upsert : .delete,
            spaceData: spaceData?.core, tabData: tabData?.core, folderData: folderData?.core,
        )
    }
}

extension BrowserSyncEntityReference {
    init(_ core: CoreSyncEntityRef) {
        self.init(entityType: .init(core.entityType), entityID: core.entityId)
    }

    var core: CoreSyncEntityRef { .init(entityType: entityType.core, entityId: entityID) }
}

// MARK: - Operations

extension BrowserSyncPatchValue<String> {
    init(_ core: CorePatch) {
        self =
            switch core {
            case .unchanged: .unchanged
            case .set(let value): .set(value)
            case .clear: .clear
            }
    }

    var core: CorePatch {
        switch self {
        case .unchanged: .unchanged
        case .set(let value): .set(value: value)
        case .clear: .clear
        }
    }
}

extension BrowserSyncSemanticSpaceCreate {
    init(_ core: CoreSyncSpaceCreate) {
        self.init(
            title: core.title, systemImageName: core.systemImageName,
            isPinnedSectionCollapsed: core.isPinnedSectionCollapsed, selectedTabID: core.selectedTabId,
        )
    }

    var core: CoreSyncSpaceCreate {
        .init(
            title: title, systemImageName: systemImageName, isPinnedSectionCollapsed: isPinnedSectionCollapsed,
            selectedTabId: selectedTabID,
        )
    }
}

extension BrowserSyncSemanticTabCreate {
    init(_ core: CoreSyncTabCreate) {
        self.init(
            spaceID: core.spaceId, placement: .init(core.placement), urlString: core.urlString,
            pinnedURLString: core.pinnedUrlString, title: core.title, userTitleOverride: core.userTitleOverride,
            faviconURLString: core.faviconUrlString, lastActivityAt: core.lastActivityAt,
        )
    }

    var core: CoreSyncTabCreate {
        .init(
            spaceId: spaceID, placement: placement.core, urlString: urlString, pinnedUrlString: pinnedURLString,
            title: title, userTitleOverride: userTitleOverride, faviconUrlString: faviconURLString,
            lastActivityAt: lastActivityAt,
        )
    }
}

extension BrowserSyncSemanticSpacePatch {
    init(_ core: CoreSyncSpacePatch) {
        self.init(
            title: core.title, systemImageName: core.systemImageName,
            isPinnedSectionCollapsed: core.isPinnedSectionCollapsed, selectedTabID: .init(core.selectedTabId),
        )
    }

    var core: CoreSyncSpacePatch {
        .init(
            title: title, systemImageName: systemImageName, isPinnedSectionCollapsed: isPinnedSectionCollapsed,
            selectedTabId: selectedTabID.core,
        )
    }
}

extension BrowserSyncSemanticTabPatch {
    init(_ core: CoreSyncTabPatch) {
        self.init(
            urlString: core.urlString, pinnedURLString: .init(core.pinnedUrlString), title: .init(core.title),
            userTitleOverride: .init(core.userTitleOverride), faviconURLString: .init(core.faviconUrlString),
            lastActivityAt: .init(core.lastActivityAt),
        )
    }

    var core: CoreSyncTabPatch {
        .init(
            urlString: urlString, pinnedUrlString: pinnedURLString.core, title: title.core,
            userTitleOverride: userTitleOverride.core, faviconUrlString: faviconURLString.core,
            lastActivityAt: lastActivityAt.core,
        )
    }
}

extension BrowserSyncSemanticTabDestination {
    init(_ core: CoreSyncTabDestination) { self.init(spaceID: core.spaceId, placement: .init(core.placement)) }

    var core: CoreSyncTabDestination { .init(spaceId: spaceID, placement: placement.core) }
}

extension BrowserSyncSemanticOperation {
    init(_ core: CoreSemanticOperation) {
        self =
            switch core {
            case .createSpace(let id, let data, let beforeID, let afterID):
                .createSpace(id: id, data: .init(data), beforeID: beforeID, afterID: afterID)
            case .createTab(let id, let data, let beforeID, let afterID):
                .createTab(id: id, data: .init(data), beforeID: beforeID, afterID: afterID)
            case .patchSpace(let id, let fields): .patchSpace(id: id, fields: .init(fields))
            case .patchTab(let id, let fields): .patchTab(id: id, fields: .init(fields))
            case .moveSpaces(let ids, let beforeID, let afterID):
                .moveSpaces(ids: ids, beforeID: beforeID, afterID: afterID)
            case .moveTabs(let ids, let destination, let beforeID, let afterID):
                .moveTabs(ids: ids, destination: .init(destination), beforeID: beforeID, afterID: afterID)
            case .deleteSpace(let id): .deleteSpace(id: id)
            case .deleteTab(let id): .deleteTab(id: id)
            }
    }

    var core: CoreSemanticOperation {
        switch self {
        case .createSpace(let id, let data, let beforeID, let afterID):
            .createSpace(id: id, data: data.core, beforeId: beforeID, afterId: afterID)
        case .createTab(let id, let data, let beforeID, let afterID):
            .createTab(id: id, data: data.core, beforeId: beforeID, afterId: afterID)
        case .patchSpace(let id, let fields): .patchSpace(id: id, fields: fields.core)
        case .patchTab(let id, let fields): .patchTab(id: id, fields: fields.core)
        case .moveSpaces(let ids, let beforeID, let afterID): .moveSpaces(
                ids: ids,
                beforeId: beforeID,
                afterId: afterID,
            )
        case .moveTabs(let ids, let destination, let beforeID, let afterID):
            .moveTabs(ids: ids, destination: destination.core, beforeId: beforeID, afterId: afterID)
        case .deleteSpace(let id): .deleteSpace(id: id)
        case .deleteTab(let id): .deleteTab(id: id)
        }
    }
}

extension BrowserSyncFolderTabCreate {
    init(_ core: CoreSyncFolderTabCreate) {
        let base = core.base
        self.init(
            spaceID: base.spaceId, placement: .init(base.placement), pinnedFolderID: core.pinnedFolderId,
            urlString: base.urlString, pinnedURLString: base.pinnedUrlString, title: base.title,
            userTitleOverride: base.userTitleOverride, faviconURLString: base.faviconUrlString,
            lastActivityAt: base.lastActivityAt,
        )
    }

    var core: CoreSyncFolderTabCreate { .init(base: base.core, pinnedFolderId: pinnedFolderID) }
}

extension BrowserSyncFolderCreate {
    init(_ core: CoreSyncFolderCreate) {
        self.init(
            spaceID: core.spaceId, parentFolderID: core.parentFolderId, title: core.title,
            systemImageName: core.systemImageName, isExpanded: core.isExpanded,
        )
    }

    var core: CoreSyncFolderCreate {
        .init(
            spaceId: spaceID, parentFolderId: parentFolderID, title: title, systemImageName: systemImageName,
            isExpanded: isExpanded,
        )
    }
}

extension BrowserSyncFolderPatch {
    init(_ core: CoreSyncFolderPatch) {
        self.init(
            title: core.title, systemImageName: .init(core.systemImageName), isExpanded: core.isExpanded,
            isExpandedIfUnset: core.isExpandedIfUnset,
        )
    }

    var core: CoreSyncFolderPatch {
        .init(
            title: title, systemImageName: systemImageName.core, isExpanded: isExpanded,
            isExpandedIfUnset: isExpandedIfUnset,
        )
    }
}

extension BrowserSyncFolderDestination {
    init(_ core: CoreSyncFolderDestination) {
        self =
            switch core {
            case .spaces: .spaces
            case .tabs(let spaceID, let placement, let folder):
                .tabs(spaceID: spaceID, placement: .init(placement), pinnedFolderID: folder)
            }
    }

    var core: CoreSyncFolderDestination {
        switch self {
        case .spaces: .spaces
        case .tabs(let spaceID, let placement, let folder):
            .tabs(spaceId: spaceID, placement: placement.core, pinnedFolderId: folder)
        }
    }
}

extension BrowserSyncFolderOperation {
    init(_ core: CoreFolderOperation) {
        let reference = { (core: CoreSyncEntityRef?) in core.map(BrowserSyncEntityReference.init) }
        self =
            switch core {
            case .createSpace(let id, let data, let before, let after):
                .createSpace(id: id, data: .init(data), before: reference(before), after: reference(after))
            case .createTab(let id, let data, let before, let after):
                .createTab(id: id, data: .init(data), before: reference(before), after: reference(after))
            case .createFolder(let id, let data, let before, let after):
                .createFolder(id: id, data: .init(data), before: reference(before), after: reference(after))
            case .patchSpace(let id, let fields): .patchSpace(id: id, fields: .init(fields))
            case .patchTab(let id, let fields): .patchTab(id: id, fields: .init(fields))
            case .patchFolder(let id, let fields): .patchFolder(id: id, fields: .init(fields))
            case .move(let items, let destination, let before, let after):
                .move(
                    items: items.map(BrowserSyncEntityReference.init), destination: .init(destination),
                    before: reference(before), after: reference(after),
                )
            case .deleteSpace(let id): .deleteSpace(id: id)
            case .deleteTab(let id): .deleteTab(id: id)
            case .deleteFolder(let id): .deleteFolder(id: id)
            }
    }

    var core: CoreFolderOperation {
        switch self {
        case .createSpace(let id, let data, let before, let after):
            .createSpace(id: id, data: data.core, before: before?.core, after: after?.core)
        case .createTab(let id, let data, let before, let after):
            .createTab(id: id, data: data.core, before: before?.core, after: after?.core)
        case .createFolder(let id, let data, let before, let after):
            .createFolder(id: id, data: data.core, before: before?.core, after: after?.core)
        case .patchSpace(let id, let fields): .patchSpace(id: id, fields: fields.core)
        case .patchTab(let id, let fields): .patchTab(id: id, fields: fields.core)
        case .patchFolder(let id, let fields): .patchFolder(id: id, fields: fields.core)
        case .move(let items, let destination, let before, let after):
            .move(items: items.map(\.core), destination: destination.core, before: before?.core, after: after?.core)
        case .deleteSpace(let id): .deleteSpace(id: id)
        case .deleteTab(let id): .deleteTab(id: id)
        case .deleteFolder(let id): .deleteFolder(id: id)
        }
    }
}

extension BrowserSyncQueuedMutation {
    init(_ core: CoreQueuedMutation) {
        self =
            switch core {
            case .legacy(let id, let changes): .legacy(.init(id: id, changes: changes.map(BrowserSyncChange.init)))
            case .semantic(let id, let operations):
                .semantic(.init(id: id, operations: operations.map(BrowserSyncSemanticOperation.init)))
            case .folders(let id, let operations):
                .folders(.init(id: id, operations: operations.map(BrowserSyncFolderOperation.init)))
            case .expiry(let id, let operations):
                .expiry(.init(id: id, operations: operations.map(BrowserSyncExpiryOperation.init)))
            case .boosts(let id, let operations):
                .boosts(.init(id: id, operations: operations.map(BrowserSyncBoostOperation.init)))
            case .mobileTabs(let id, let operations):
                .mobileTabs(.init(id: id, operations: operations.map(BrowserSyncMobileTabOperation.init)))
            }
    }

    var core: CoreQueuedMutation {
        switch self {
        case .legacy(let row): .legacy(id: row.id, changes: row.changes.map(\.core))
        case .semantic(let row): .semantic(id: row.id, operations: row.operations.map(\.core))
        case .folders(let row): .folders(id: row.id, operations: row.operations.map(\.core))
        case .expiry(let row): .expiry(id: row.id, operations: row.operations.map(\.core))
        case .boosts(let row): .boosts(id: row.id, operations: row.operations.map(\.core))
        case .mobileTabs(let row): .mobileTabs(id: row.id, operations: row.operations.map(\.core))
        }
    }
}

// MARK: - Expiry, boosts and mobile tabs

extension BrowserSyncExpiryOperation {
    init(_ core: CoreSyncExpiryOperation) {
        self.init(
            id: core.entityId, expectedServerSeq: Int(core.expectedServerSeq),
            inactiveForSeconds: Int(core.inactiveForSeconds),
        )
    }

    var core: CoreSyncExpiryOperation {
        .init(
            entityId: entityID, expectedServerSeq: Int64(expectedServerSeq),
            inactiveForSeconds: Int64(inactiveForSeconds),
        )
    }
}

extension BrowserBoostColors {
    /// The tint as stored: its initializer would normalize the hue.
    init(_ core: CoreBoostColors) {
        self.init(
            tint: core.tint.map { core in
                var tint = Tint(hue: 0, saturation: 0)
                tint.hue = core.hue
                tint.saturation = core.saturation
                tint.secondaryHueOffset = core.secondaryHueOffset
                return tint
            },
            invertsLightness: core.invertsLightness, contrast: core.contrast, brightness: core.brightness,
            originalSaturation: core.originalSaturation,
        )
    }

    var core: CoreBoostColors {
        .init(
            tint: tint.map { .init(hue: $0.hue, saturation: $0.saturation, secondaryHueOffset: $0.secondaryHueOffset) },
            invertsLightness: invertsLightness, contrast: contrast, brightness: brightness,
            originalSaturation: originalSaturation,
        )
    }
}

extension BrowserBoostTextCase {
    init(_ core: CoreBoostTextCase) {
        self =
            switch core {
            case .capitalize: .capitalize
            case .uppercase: .uppercase
            case .lowercase: .lowercase
            }
    }

    var core: CoreBoostTextCase {
        switch self {
        case .capitalize: .capitalize
        case .uppercase: .uppercase
        case .lowercase: .lowercase
        }
    }
}

extension BrowserSyncBoostStyle {
    init(_ core: CoreSyncBoostStyle) {
        self.init(
            colors: core.colors.map(BrowserBoostColors.init), fontFamily: core.fontFamily,
            textCase: core.textCase.map(BrowserBoostTextCase.init), textZoom: core.textZoom,
        )
    }

    var core: CoreSyncBoostStyle {
        .init(colors: colors?.core, fontFamily: fontFamily, textCase: textCase?.core, textZoom: textZoom)
    }
}

extension BrowserSyncBoostRecord {
    init(_ core: CoreSyncBoostRecord) {
        self.init(
            host: core.host, isEnabled: core.isEnabled, css: core.css, javaScript: core.javaScript,
            zappedSelectors: core.zappedSelectors, title: core.title, style: core.style.map(BrowserSyncBoostStyle.init),
        )
    }

    var core: CoreSyncBoostRecord {
        .init(
            host: host, isEnabled: isEnabled, css: css, javaScript: javaScript, zappedSelectors: zappedSelectors,
            title: title, style: style?.core,
        )
    }
}

extension BrowserSyncBoostEntry {
    init(_ core: CoreSyncBoostEntry) { self.init(id: core.id, record: .init(core.record)) }

    var core: CoreSyncBoostEntry { .init(id: id, record: record.core) }
}

extension BrowserSyncBoostOperation {
    init(_ core: CoreSyncBoostOperation) {
        self =
            switch core {
            case .upsert(let id, let record): .upsert(id: id, record: .init(record))
            case .delete(let id): .delete(id: id)
            }
    }

    var core: CoreSyncBoostOperation {
        switch self {
        case .upsert(let id, let record): .upsert(id: id, record: record.core)
        case .delete(let id): .delete(id: id)
        }
    }
}

extension BrowserSyncMobileTabRecord {
    /// Dates as stored: the initializer would round them to the second.
    init(_ core: CoreSyncMobileTabRecord) {
        self.init(urlString: core.urlString, title: core.title, createdAt: Date())
        self.createdAt = Date(timeIntervalSinceReferenceDate: core.createdAt)
        self.lastActivityAt = core.lastActivityAt.map(Date.init(timeIntervalSinceReferenceDate:))
    }

    var core: CoreSyncMobileTabRecord {
        .init(
            urlString: urlString, title: title, createdAt: createdAt.timeIntervalSinceReferenceDate,
            lastActivityAt: lastActivityAt?.timeIntervalSinceReferenceDate,
        )
    }
}

extension BrowserSyncMobileTabEntry {
    init(_ core: CoreSyncMobileTabEntry) { self.init(id: core.id, record: .init(core.record)) }

    var core: CoreSyncMobileTabEntry { .init(id: id, record: record.core) }
}

extension BrowserSyncMobileTabOperation {
    init(_ core: CoreSyncMobileTabOperation) {
        self =
            switch core {
            case .upsert(let id, let record): .upsert(id: id, record: .init(record))
            case .delete(let id): .delete(id: id)
            }
    }

    var core: CoreSyncMobileTabOperation {
        switch self {
        case .upsert(let id, let record): .upsert(id: id, record: record.core)
        case .delete(let id): .delete(id: id)
        }
    }
}

// MARK: - Baseline and replay

extension BrowserSyncOutboxBaseline.Entity {
    init(_ core: CoreSyncBaselineEntity) { self.init(serverSeq: Int(core.serverSeq), change: .init(core.change)) }

    var core: CoreSyncBaselineEntity { .init(serverSeq: Int64(serverSeq), change: change.core) }
}

extension BrowserSyncOutboxBaseline {
    var core: CoreSyncBaseline {
        .init(
            entities: entities.mapValues(\.core),
            deletedKeys: Array(deletedKeys),
        )
    }
}

extension BrowserSyncEventTabData {
    init(_ core: CoreSyncEventTabData) {
        self.init(
            id: core.id, spaceID: core.spaceId, placement: core.placement.map(BrowserTabPlacement.init),
            rank: core.rank, urlString: core.urlString, pinnedURLString: core.pinnedUrlString, title: core.title,
            userTitleOverride: core.userTitleOverride, faviconURLString: core.faviconUrlString,
            lastActivityAt: core.lastActivityAt, pinnedFolderID: core.pinnedFolderId,
        )
    }

    var core: CoreSyncEventTabData {
        .init(
            id: id, spaceId: spaceID, placement: placement?.core, rank: rank, urlString: urlString,
            pinnedUrlString: pinnedURLString, title: title, userTitleOverride: userTitleOverride,
            faviconUrlString: faviconURLString, lastActivityAt: lastActivityAt, pinnedFolderId: pinnedFolderID,
        )
    }
}

extension BrowserSyncAutoArchiveData {
    init(_ core: CoreSyncAutoArchive) {
        self.init(archivedAt: core.archivedAt, sourceServerSeq: Int(core.sourceServerSeq), tab: .init(core.tab))
    }

    var core: CoreSyncAutoArchive {
        .init(archivedAt: archivedAt, sourceServerSeq: Int64(sourceServerSeq), tab: tab.core)
    }
}

extension BrowserSyncEventData {
    init(_ core: CoreSyncEventData) {
        self =
            switch core {
            case .space(let space): .space(.init(
                    id: space.id, title: space.title, systemImageName: space.systemImageName, rank: space.rank,
                    isPinnedSectionCollapsed: space.isPinnedSectionCollapsed, selectedTabID: space.selectedTabId,
                ))
            case .tab(let tab): .tab(.init(tab))
            case .folder(let folder): .folder(.init(
                    id: folder.id, spaceID: folder.spaceId, parentFolderID: folder.parentFolderId, title: folder.title,
                    systemImageName: folder.systemImageName, rank: folder.rank, isExpanded: folder.isExpanded,
                ))
            case .boost(let boost): .boost(.init(
                    id: boost.id, host: boost.host, isEnabled: boost.isEnabled, css: boost.css,
                    javaScript: boost.javaScript, zappedSelectors: boost.zappedSelectors, title: boost.title,
                    style: boost.style.map(BrowserSyncBoostStyle.init),
                ))
            case .mobileTab(let tab): .mobileTab(.init(
                    id: tab.id, urlString: tab.urlString, title: tab.title, createdAt: tab.createdAt,
                    lastActivityAt: tab.lastActivityAt,
                ))
            case .deleted(let id, let recovery): .deleted(
                    id: id,
                    autoArchive: recovery.map(BrowserSyncAutoArchiveData.init),
                )
            case .unknown: .unknown
            }
    }

    var core: CoreSyncEventData {
        switch self {
        case .space(let space): .space(data: .init(
                id: space.id, title: space.title, systemImageName: space.systemImageName, rank: space.rank,
                isPinnedSectionCollapsed: space.isPinnedSectionCollapsed, selectedTabId: space.selectedTabID,
            ))
        case .tab(let tab): .tab(data: tab.core)
        case .folder(let folder): .folder(data: .init(
                id: folder.id, spaceId: folder.spaceID, parentFolderId: folder.parentFolderID, title: folder.title,
                systemImageName: folder.systemImageName, rank: folder.rank, isExpanded: folder.isExpanded,
            ))
        case .boost(let boost): .boost(data: .init(
                id: boost.id, host: boost.host, isEnabled: boost.isEnabled, css: boost.css,
                javaScript: boost.javaScript, zappedSelectors: boost.zappedSelectors, title: boost.title,
                style: boost.style?.core,
            ))
        case .mobileTab(let tab): .mobileTab(data: .init(
                id: tab.id, urlString: tab.urlString, title: tab.title, createdAt: tab.createdAt,
                lastActivityAt: tab.lastActivityAt,
            ))
        case .deleted(let id, let recovery): .deleted(id: id, autoArchive: recovery?.core)
        case .unknown: .unknown
        }
    }
}

extension BrowserSyncEvent {
    init(_ core: CoreSyncEvent) {
        self.init(
            serverSeq: Int(core.serverSeq), deviceID: core.deviceId, entityType: core.entityType,
            entityID: core.entityId, op: core.op, data: .init(core.data), createdAt: core.createdAt,
        )
    }

    var core: CoreSyncEvent {
        .init(
            serverSeq: Int64(serverSeq), deviceId: deviceID, entityType: entityType, entityId: entityID, op: op,
            data: data.core, createdAt: createdAt,
        )
    }
}

extension BrowserSyncQueuedRowIdentity {
    var core: CoreSyncQueuedRowIdentity { .init(protocolVersion: Int64(protocolVersion), payload: payload) }
}

extension BrowserSyncOutboxReplayState {
    init(_ core: CoreSyncReplayState) {
        self.init(values: core.values.mapValues(BrowserSyncChange.init), deleted: Set(core.deleted))
    }

    var core: CoreSyncReplayState { .init(values: values.mapValues(\.core), deleted: Array(deleted)) }
}

// MARK: - Store records

extension BrowserSyncOwner {
    var core: CoreSyncOwner { .init(baseUrl: baseURL.absoluteString, userId: userID) }
}

extension BrowserSessionWrite {
    var core: CoreSessionWrite {
        let origin: CoreSessionWriteOrigin =
            switch self.origin {
            case .local(let syncMove): .local(syncMove: syncMove.map { $0.items.map(\.core) })
            case .remoteProjection: .remoteProjection
            }
        let action: CoreTabArchiveAction? = archiveAction.map { action in
            switch action {
            case .insert(let entry): .insert(entry: entry.core)
            case .restore(let archiveID, let tabID): .restore(archiveId: archiveID, tabId: tabID)
            }
        }
        return .init(
            snapshot: snapshot.core, origin: origin, archiveAction: action,
            archiveProjectionSnapshot: archiveProjectionSnapshot?.core,
        )
    }
}

extension BrowserTabArchiveCursor {
    init(_ core: CoreTabArchiveCursor) { self.init(archivedAt: core.archivedAt, id: core.id) }

    var core: CoreTabArchiveCursor { .init(archivedAt: archivedAt, id: id) }
}

extension BrowserTabArchivePage {
    init(_ core: CoreTabArchivePage) {
        self.init(
            entries: core.entries.map(BrowserTabArchiveEntry.init),
            nextCursor: core.nextCursor.map(BrowserTabArchiveCursor.init),
        )
    }
}

extension BrowserSyncExpirySchedulingState {
    var core: CoreSyncExpirySchedulingState {
        .init(inactiveForSeconds: inactiveForSeconds.map(Int64.init), protectedTabIds: Array(protectedTabIDs))
    }
}

extension BrowserSyncExpiryCandidateCursor {
    var core: CoreSyncExpiryCandidateCursor { .init(serverSeq: Int64(serverSeq), entityId: entityID) }
}

extension BrowserSyncBoostBaseline {
    init(_ core: CoreSyncBoostBaseline) {
        self.init(entries: core.entries.mapValues {
            Entry(serverSeq: Int($0.serverSeq), record: $0.record.map(BrowserSyncBoostRecord.init))
        })
    }

    var core: CoreSyncBoostBaseline {
        .init(entries: entries.mapValues { .init(serverSeq: Int64($0.serverSeq), record: $0.record?.core) })
    }
}

extension BrowserSyncBoostState {
    init(_ core: CoreSyncBoostState) {
        self.init(
            live: core.live.mapValues { Live(rank: Int($0.rank), record: .init($0.record)) },
            deleted: Set(core.deleted),
        )
    }

    var core: CoreSyncBoostState {
        .init(live: live.mapValues { .init(rank: Int64($0.rank), record: $0.record.core) }, deleted: Array(deleted))
    }
}

extension BrowserSyncMobileTabBaseline {
    init(_ core: CoreSyncMobileTabBaseline) {
        self.init(entries: core.entries.mapValues {
            Entry(serverSeq: Int($0.serverSeq), record: $0.record.map(BrowserSyncMobileTabRecord.init))
        })
    }

    var core: CoreSyncMobileTabBaseline {
        .init(entries: entries.mapValues { .init(serverSeq: Int64($0.serverSeq), record: $0.record?.core) })
    }
}

extension BrowserSyncMobileTabState {
    init(_ core: CoreSyncMobileTabState) {
        self.init(live: core.live.mapValues(BrowserSyncMobileTabRecord.init), deleted: Set(core.deleted))
    }

    var core: CoreSyncMobileTabState {
        .init(live: live.mapValues(\.core), deleted: Array(deleted))
    }
}

// MARK: - Service and wire records

extension BrowserAuthSession {
    init(_ core: CoreAuthSession) {
        self.init(
            accessToken: core.accessToken, userID: core.userId, userEmail: core.userEmail, deviceID: core.deviceId,
            serverURL: core.serverUrl.flatMap(URL.init(string:)),
        )
    }

    var core: CoreAuthSession {
        .init(
            accessToken: accessToken, userId: userID, userEmail: userEmail, deviceId: deviceID,
            serverUrl: serverURL?.absoluteString,
        )
    }
}

extension BrowserSyncBindingState {
    init(_ core: CoreSyncBindingState) {
        self =
            switch core {
            case .needsConsent: .needsConsent
            case .enabled: .enabled
            case .paused: .paused
            case .differentAccount: .differentAccount
            }
    }

    var core: CoreSyncBindingState {
        switch self {
        case .needsConsent: .needsConsent
        case .enabled: .enabled
        case .paused: .paused
        case .differentAccount: .differentAccount
        }
    }
}

extension BrowserSyncFailurePhase {
    init(_ core: CoreSyncPhase) {
        self = core == .push ? .push : .pull
    }
}

extension BrowserRemoteSyncError {
    init?(bootstrapVersion: Int64) {
        switch bootstrapVersion {
        case 4: self = .folderBootstrapRequired
        case 5: self = .expiryBootstrapRequired
        case 6: self = .boostBootstrapRequired
        case 7: self = .mobileTabBootstrapRequired
        default: return nil
        }
    }

    /// The protocol version whose bootstrap the server asked for.
    var bootstrapVersion: Int64? {
        switch self {
        case .folderBootstrapRequired: 4
        case .expiryBootstrapRequired: 5
        case .boostBootstrapRequired: 6
        case .mobileTabBootstrapRequired: 7
        default: nil
        }
    }
}

private func coreStatus(_ raw: String) -> CoreSyncOutcomeStatus {
    switch raw {
    case "applied": .applied
    case "deleted": .deleted
    default: .rejected
    }
}

private func rawStatus(_ core: CoreSyncOutcomeStatus) -> String {
    switch core {
    case .applied: "applied"
    case .deleted: "deleted"
    case .rejected: "rejected"
    }
}

extension BrowserSyncPullResponse {
    init(_ core: CoreSyncPullResponse) {
        self.init(
            cursor: Int(core.cursor), events: core.events.map(BrowserSyncEvent.init),
            protocolVersion: core.protocolVersion.map(Int.init),
            supportedPushVersions: core.supportedPushVersions?.map(Int.init),
            capabilities: core.capabilities,
        )
    }

    var core: CoreSyncPullResponse {
        .init(
            protocolVersion: protocolVersion.map(Int64.init),
            supportedPushVersions: supportedPushVersions?.map(Int64.init), capabilities: capabilities,
            cursor: Int64(cursor), events: events.map(\.core),
        )
    }
}

extension BrowserSyncPushResponse {
    init(_ core: CoreSyncPushResponse) {
        self.init(
            cursor: Int(core.cursor), events: core.events.map(BrowserSyncEvent.init),
            protocolVersion: core.protocolVersion.map(Int.init), mutationID: core.mutationId,
        )
    }

    var core: CoreSyncPushResponse {
        .init(
            protocolVersion: protocolVersion.map(Int64.init), mutationId: mutationID, cursor: Int64(cursor),
            events: events.map(\.core), outcomes: [],
        )
    }
}

extension BrowserSyncSemanticOutcome {
    init(_ core: CoreSyncOutcome) {
        self.init(
            operationIndex: Int(core.operationIndex), status: Status(rawValue: rawStatus(core.status)) ?? .rejected,
            reason: core.reason,
        )
    }

    var core: CoreSyncOutcome {
        .init(operationIndex: Int64(operationIndex), status: coreStatus(status.rawValue), reason: reason)
    }
}

extension BrowserSyncExpiryOutcome {
    init(_ core: CoreSyncOutcome) {
        self.init(
            operationIndex: Int(core.operationIndex), status: Status(rawValue: rawStatus(core.status)) ?? .rejected,
            reason: core.reason.flatMap(Reason.init(rawValue:)),
        )
    }

    var core: CoreSyncOutcome {
        .init(operationIndex: Int64(operationIndex), status: coreStatus(status.rawValue), reason: reason?.rawValue)
    }
}

extension BrowserSyncBoostOutcome {
    init(_ core: CoreSyncOutcome) {
        self.init(
            operationIndex: Int(core.operationIndex), status: Status(rawValue: rawStatus(core.status)) ?? .rejected,
            reason: core.reason,
        )
    }

    var core: CoreSyncOutcome {
        .init(operationIndex: Int64(operationIndex), status: coreStatus(status.rawValue), reason: reason)
    }
}

extension BrowserSyncSemanticPushResponse {
    init(_ core: CoreSyncPushResponse) {
        self.init(
            protocolVersion: Int(core.protocolVersion ?? 0), mutationID: core.mutationId ?? "",
            cursor: Int(core.cursor),
            events: core.events.map(BrowserSyncEvent.init),
            outcomes: core.outcomes.map(BrowserSyncSemanticOutcome.init),
        )
    }

    var core: CoreSyncPushResponse {
        .init(
            protocolVersion: Int64(protocolVersion), mutationId: mutationID, cursor: Int64(cursor),
            events: events.map(\.core), outcomes: outcomes.map(\.core),
        )
    }
}

extension BrowserSyncFolderPushResponse {
    init(_ core: CoreSyncPushResponse) {
        self.init(
            protocolVersion: Int(core.protocolVersion ?? 0), mutationID: core.mutationId ?? "",
            cursor: Int(core.cursor),
            events: core.events.map(BrowserSyncEvent.init),
            outcomes: core.outcomes.map(BrowserSyncSemanticOutcome.init),
        )
    }

    var core: CoreSyncPushResponse {
        .init(
            protocolVersion: Int64(protocolVersion), mutationId: mutationID, cursor: Int64(cursor),
            events: events.map(\.core), outcomes: outcomes.map(\.core),
        )
    }
}

extension BrowserSyncExpiryPushResponse {
    init(_ core: CoreSyncPushResponse) {
        self.init(
            protocolVersion: Int(core.protocolVersion ?? 0), mutationID: core.mutationId ?? "",
            cursor: Int(core.cursor),
            events: core.events.map(BrowserSyncEvent.init), outcomes: core.outcomes.map(BrowserSyncExpiryOutcome.init),
        )
    }

    var core: CoreSyncPushResponse {
        .init(
            protocolVersion: Int64(protocolVersion), mutationId: mutationID, cursor: Int64(cursor),
            events: events.map(\.core), outcomes: outcomes.map(\.core),
        )
    }
}

extension BrowserSyncBoostPushResponse {
    init(_ core: CoreSyncPushResponse) {
        self.init(
            protocolVersion: Int(core.protocolVersion ?? 0), mutationID: core.mutationId ?? "",
            cursor: Int(core.cursor),
            events: core.events.map(BrowserSyncEvent.init), outcomes: core.outcomes.map(BrowserSyncBoostOutcome.init),
        )
    }

    var core: CoreSyncPushResponse {
        .init(
            protocolVersion: Int64(protocolVersion), mutationId: mutationID, cursor: Int64(cursor),
            events: events.map(\.core), outcomes: outcomes.map(\.core),
        )
    }
}

extension BrowserSyncMobileTabPushResponse {
    init(_ core: CoreSyncPushResponse) {
        self.init(
            protocolVersion: Int(core.protocolVersion ?? 0), mutationID: core.mutationId ?? "",
            cursor: Int(core.cursor),
            events: core.events.map(BrowserSyncEvent.init), outcomes: core.outcomes.map(BrowserSyncBoostOutcome.init),
        )
    }

    var core: CoreSyncPushResponse {
        .init(
            protocolVersion: Int64(protocolVersion), mutationId: mutationID, cursor: Int64(cursor),
            events: events.map(\.core), outcomes: outcomes.map(\.core),
        )
    }
}

/// The receipt checks of `sync::service`, as the app's errors.
func checkSyncReceipt(_ mutation: BrowserSyncQueuedMutation, _ response: CoreSyncPushResponse) throws {
    switch coreSyncReceiptCheck(mutation: mutation.core, response: response) {
    case .valid: return
    case .invalidReceipt: throw BrowserRemoteSyncError.invalidMutationReceipt
    case .invalidEvent: throw BrowserSyncOutboxError.invalidEvent
    }
}
