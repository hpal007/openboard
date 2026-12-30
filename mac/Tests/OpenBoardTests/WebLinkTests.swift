import AppKit
import XCTest
@testable import OpenBoard

final class WebLinkTests: XCTestCase {
    private let refused = [
        "", "example.com", "https://", "https:example.com", "file:///System/Applications/Calculator.app", "smb://server/share",
        "javascript:alert(1)", "x-apple.systempreferences:", "vscode://file/etc/hosts", "docs/plan.md",
    ]

    func testOnlyWebAddressesOpen() {
        XCTAssertEqual(WebLink.url("https://github.com/o/r/issues/1")?.absoluteString, "https://github.com/o/r/issues/1")
        XCTAssertEqual(WebLink.url(" HTTP://example.com ")?.host(), "example.com")
        for text in refused + ["mailto:a@example.com"] { XCTAssertNil(WebLink.url(text), text) }
    }

    @MainActor func testNotesLinkOnlyWebAndEmailAddresses() {
        func link(_ target: String) -> URL? {
            let storage = NSTextStorage(string: "[label](\(target))")
            MarkdownStyler.style(storage, active: nil)
            return storage.attribute(.link, at: 1, effectiveRange: nil) as? URL
        }
        XCTAssertEqual(link("https://example.com")?.absoluteString, "https://example.com")
        XCTAssertEqual(link("mailto:a@example.com")?.scheme, "mailto")
        for text in refused { XCTAssertNil(link(text), text) }
    }
}
