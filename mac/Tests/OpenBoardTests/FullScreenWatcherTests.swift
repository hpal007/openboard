import AppKit
import XCTest
@testable import OpenBoard

final class FullScreenWatcherTests: XCTestCase {
    @MainActor func testOnlyItsOwnWindowCounts() {
        _ = NSApplication.shared
        func window() -> NSWindow {
            NSWindow(contentRect: NSRect(x: 0, y: 0, width: 300, height: 200), styleMask: [.titled, .resizable], backing: .buffered, defer: true)
        }
        let mine = window(), other = window()
        var reported: [Bool] = []
        let watcher = FullScreenWatcher.Watcher()
        watcher.onChange = { reported.append($0) }
        func settle() { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }

        mine.contentView?.addSubview(watcher)
        settle()
        XCTAssertEqual(reported, [false], "joining a window that isn't in full screen says so")

        for name in [NSWindow.willEnterFullScreenNotification, NSWindow.willExitFullScreenNotification] {
            NotificationCenter.default.post(name: name, object: other)
        }
        settle()
        XCTAssertEqual(reported, [false], "another window going into full screen and out of it changes nothing")

        NotificationCenter.default.post(name: NSWindow.willEnterFullScreenNotification, object: mine)
        settle()
        NotificationCenter.default.post(name: NSWindow.willExitFullScreenNotification, object: mine)
        settle()
        XCTAssertEqual(reported, [false, true, false])

        // Moved to another window, it follows that one only.
        other.contentView?.addSubview(watcher)
        settle()
        NotificationCenter.default.post(name: NSWindow.willEnterFullScreenNotification, object: mine)
        settle()
        XCTAssertEqual(reported, [false, true, false, false])
        NotificationCenter.default.post(name: NSWindow.willEnterFullScreenNotification, object: other)
        settle()
        XCTAssertEqual(reported, [false, true, false, false, true])
    }
}
