import XCTest
@testable import OpenBoard

/// Where the ⌘K panel goes: centered on the window, dragged, snapped, and kept on the screen.
final class SearchPanelPlaceTests: XCTestCase {
    private func place(window: CGRect = CGRect(x: 100, y: 200, width: 1200, height: 700), card: CGFloat = 480) -> SearchPanelPlace {
        var area = window
        area.size.height -= 28
        return SearchPanelPlace(window: window, area: area, screen: CGRect(x: 0, y: 0, width: 1600, height: 1000),
                                cardHeight: card, headerHeight: 50)
    }

    func testOpensCenteredBelowTheTitleBar() {
        XCTAssertEqual(place().topLeft(offset: .zero), CGPoint(x: 700 - 320, y: 900 - 28 - 70))
    }

    func testSnapsOnEachAxisByItself() {
        XCTAssertEqual(place().dragged(to: CGSize(width: 11, height: -11)), .zero)
        XCTAssertEqual(place().dragged(to: CGSize(width: -8, height: -90)), CGSize(width: 0, height: -90))
        XCTAssertEqual(place().dragged(to: CGSize(width: 60, height: 5)), CGSize(width: 60, height: 0))
        XCTAssertEqual(place().dragged(to: CGSize(width: 12, height: 12)), CGSize(width: 12, height: 12))
    }

    func testTheSearchRowStaysOverTheWindow() {
        let far = place(card: 100).dragged(to: CGSize(width: 9000, height: -9000))
        let corner = place(card: 100).topLeft(offset: far)
        XCTAssertEqual(corner, CGPoint(x: 1300 - 640, y: 250))
    }

    func testResultsMayHangBelowTheWindowButNotTheScreen() {
        let low = CGSize(width: 0, height: -300)
        // 802 - 300 leaves 502 above the screen's bottom edge.
        XCTAssertEqual(place(card: 480).topLeft(offset: low).y, 502)
        XCTAssertEqual(place(card: 560).topLeft(offset: low).y, 560)
        XCTAssertEqual(place(card: 150).topLeft(offset: low).y, 502)
    }

    func testAWindowNarrowerThanThePanelKeepsItCentered() {
        let narrow = place(window: CGRect(x: 500, y: 200, width: 500, height: 700))
        XCTAssertEqual(narrow.topLeft(offset: CGSize(width: 200, height: 0)).x, 750 - 320)
    }
}
