import XCTest
@testable import OpenBoard

final class BoardDropLayoutTests: XCTestCase {
    @MainActor func testMatchesOriginalUniformLayoutWithoutPlaceholder() async {
        var layout = BoardDropLayout()
        layout.update((0..<100).map(String.init))
        let frames = Dictionary(uniqueKeysWithValues: (0..<100).map {
            (String($0), CGRect(x: 0, y: $0 * 72, width: 240, height: 64))
        })
        for y in stride(from: -10, through: 7250, by: 3) {
            // Frozen reference: the original 64 pt cards plus 8 pt spacing.
            let reference = (0..<100).first { Double(y) < Double($0 * 72 + 32) } ?? 100
            XCTAssertEqual(layout.slot(at: CGFloat(y), excluding: "other", frames: frames,
                                       viewport: CGRect(x: 0, y: 0, width: 240, height: 7300)), reference)
        }
    }

    @MainActor func testLazyLaneUsesRealIndicesAndVariableHeights() async {
        var layout = BoardDropLayout()
        layout.update((0..<1000).map(String.init))
        let viewport = CGRect(x: 0, y: 100, width: 240, height: 400)
        let frames = [
            "500": CGRect(x: 0, y: 80, width: 240, height: 120),
            "501": CGRect(x: 0, y: 208, width: 240, height: 52),
            "502": CGRect(x: 0, y: 268, width: 240, height: 190),
            // A stale offscreen measurement cannot change the answer.
            "2": CGRect(x: 0, y: -200, width: 240, height: 100),
        ]
        XCTAssertEqual(layout.slot(at: 110, excluding: "0", frames: frames, viewport: viewport), 499)
        XCTAssertEqual(layout.slot(at: 240, excluding: "0", frames: frames, viewport: viewport), 501)
        XCTAssertEqual(layout.slot(at: 490, excluding: "0", frames: frames, viewport: viewport), 502)
    }

    @MainActor func testInlineCreationOffsetAndUnmeasuredLane() async {
        var layout = BoardDropLayout()
        layout.update(["a", "b"])
        let viewport = CGRect(x: 0, y: 0, width: 240, height: 500)
        let frames = ["a": CGRect(x: 0, y: 120, width: 240, height: 80),
                      "b": CGRect(x: 0, y: 208, width: 240, height: 80)]
        XCTAssertEqual(layout.slot(at: 150, excluding: "other", frames: frames, viewport: viewport), 0)
        XCTAssertNil(layout.slot(at: 150, excluding: "other", frames: [:], viewport: viewport))
        layout.update(["a"])
        XCTAssertEqual(layout.slot(at: 150, excluding: "a", frames: [:], viewport: viewport), 0)
    }

    @MainActor func testOrderChangesDiscardOldIndices() async {
        var layout = BoardDropLayout()
        layout.update(["a", "b", "c"])
        layout.update(["c", "a"])
        let frame = CGRect(x: 0, y: 0, width: 240, height: 100)
        XCTAssertEqual(layout.slot(at: 20, excluding: "other", frames: ["c": frame], viewport: frame), 0)
        XCTAssertNil(layout.slot(at: 20, excluding: "other", frames: ["b": frame], viewport: frame))
    }

    @MainActor func testEdgeSpeedIsSymmetricAndBounded() async {
        XCTAssertEqual(BoardDrag.edgeSpeed(300, lower: 0, upper: 600), 0)
        XCTAssertEqual(BoardDrag.edgeSpeed(32, lower: 0, upper: 600), -450)
        XCTAssertEqual(BoardDrag.edgeSpeed(568, lower: 0, upper: 600), 450)
        XCTAssertEqual(BoardDrag.edgeSpeed(-100, lower: 0, upper: 600), -900)
        XCTAssertEqual(BoardDrag.edgeSpeed(700, lower: 0, upper: 600), 900)
        XCTAssertEqual(BoardDrag.edgeSpeed(0, lower: 0, upper: 0), 0)
    }
    @MainActor func testOutgoingCardCannotEraseOrReplaceDestinationGeometry() async {
        let geometry = BoardGeometry()
        let source = UUID(), destination = UUID()
        let old = CGRect(x: 0, y: 0, width: 240, height: 80)
        let new = CGRect(x: 260, y: 100, width: 240, height: 80)
        geometry.measureCard("task", owner: source, frame: old)
        geometry.measureCard("task", owner: destination, frame: new)
        geometry.measureCard("task", owner: source, frame: old.offsetBy(dx: 0, dy: 10))
        XCTAssertEqual(geometry.cards["task"], new)
        geometry.removeCard("task", owner: source)
        XCTAssertEqual(geometry.cards["task"], new)
        geometry.removeCard("task", owner: destination)
        XCTAssertNil(geometry.cards["task"])
    }

}
