// BrowserToolbarConfigurationTests.swift

import CoreGraphics
import Testing

@Test func toolbarItemsRoundTripThroughStorageAndUnknownOnesAreDropped() {
    let configuration = BrowserToolbarConfiguration(items: [.back, .command(.zoomIn), .flexibleSpace, .address])
    #expect(BrowserToolbarConfiguration(storedValues: configuration.storedValues) == configuration)
    #expect(BrowserToolbarConfiguration(storedValues: ["back", "from-the-future", "command:nope"]).items == [.back])
}

@Test func onlyAFlexibleSpaceCanRepeat() {
    var configuration = BrowserToolbarConfiguration(items: [.back, .back, .flexibleSpace, .flexibleSpace])
    #expect(configuration.items == [.back, .flexibleSpace, .flexibleSpace])
    #expect(configuration.availableItems.contains(.flexibleSpace))
    #expect(!configuration.availableItems.contains(.back))
    configuration.insert(.back, at: 3)
    #expect(configuration.items == [.flexibleSpace, .flexibleSpace, .back], "Inserting an item already there moves it")
}

@Test func movingCountsTheBarAsTheDropIndicatorShowsIt() {
    var configuration = BrowserToolbarConfiguration(items: [.back, .forward, .reload])
    configuration.move(from: 0, to: 2)
    #expect(configuration.items == [.forward, .back, .reload])
    configuration.move(from: 2, to: 0)
    #expect(configuration.items == [.reload, .forward, .back])
    configuration.remove(at: 1)
    #expect(configuration.items == [.reload, .back])
    configuration.remove(at: 9)
    #expect(configuration.items == [.reload, .back])
}

@Test func twoFlexibleSpacesCenterWhatIsBetweenThem() {
    let spans = BrowserToolbarConfiguration.spans(
        for: [30, 30, nil, 200, nil, 60],
        spacing: 0,
        padding: 0,
        length: 600,
    )
    let address = spans[3]
    #expect(address.start + address.width / 2 == 300, "Uneven sides still center the address")
    #expect(spans.last.map { $0.start + $0.width } == 600)

    let tight = BrowserToolbarConfiguration.spans(for: [300, nil, 100, nil, 10], spacing: 0, padding: 0, length: 420)
    #expect(tight[2].start >= 300, "Items never overlap when the center doesn't fit")
    #expect(tight.last.map { $0.start + $0.width } == 420)
}

@Test func aDropLandsInTheNearestGap() {
    let frames = [CGRect(x: 0, y: 0, width: 10, height: 10), CGRect(x: 10, y: 0, width: 10, height: 10)]
    #expect(BrowserToolbarEditOverlay.dropIndex(at: 2, frames: frames) == 0)
    #expect(BrowserToolbarEditOverlay.dropIndex(at: 8, frames: frames) == 1)
    #expect(BrowserToolbarEditOverlay.dropIndex(at: 99, frames: frames) == 2)
}

@Test func mirroredToolbarKeepsStoredIndicesWhenDraggingFromTheRight() {
    let frames = [CGRect(x: 46, y: 0, width: 28, height: 28), CGRect(x: 6, y: 0, width: 34, height: 28)]
    for (x, index, edge) in [(72, 0, 75), (42, 1, 41), (10, 2, 5)] {
        #expect(BrowserToolbarEditOverlay.dropIndex(at: CGFloat(x), frames: frames, mirrored: true) == index)
        #expect(BrowserToolbarEditOverlay
            .dropEdge(index: index, frames: frames, width: 80, mirrored: true) == CGFloat(edge))
    }
}

@Test func mirroredToolbarKeepsNavigationAndAddressPairsInReadingOrder() {
    let original = BrowserToolbarConfiguration.standard
    var layout = original.mirroringPairs()
    #expect(Array(layout.items.reversed().suffix(3)) == [.reload, .back, .forward])
    #expect(Array(layout.items.reversed().dropFirst(4).prefix(2)) == [.copyLink, .address])
    #expect(layout.mirroringPairs() == original)
    layout.remove(at: 1)
    let saved = layout.mirroringPairs()
    #expect(!saved.items.contains(.back))
    #expect(saved.items.contains(.forward))
    #expect(saved.mirroringPairs() == layout)
}
