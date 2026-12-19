import AppKit
import SwiftUI

/// Stops the section headers of the `List` it sits behind from sticking to the top as it scrolls.
/// A stuck header draws its own opaque band, much darker than the page in dark mode, while the rest
/// of the list shows the page through (`scrollContentBackground(.hidden)`). SwiftUI has no setting
/// for it, so this finds the list's AppKit table, the nearest one around it, and turns floating off.
struct UnpinnedListHeaders: NSViewRepresentable {
    final class Probe: NSView {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            // The list is built in the same pass; look for it once it's in the window.
            DispatchQueue.main.async { [weak self] in self?.unpin() }
        }

        private func unpin() {
            var ancestor = superview
            while let view = ancestor {
                if let table = Self.table(in: view) {
                    table.floatsGroupRows = false
                    return
                }
                ancestor = view.superview
            }
        }

        private static func table(in view: NSView) -> NSTableView? {
            if let table = view as? NSTableView { return table }
            return view.subviews.lazy.compactMap(table(in:)).first
        }
    }

    func makeNSView(context: Context) -> NSView {
        Probe()
    }

    func updateNSView(_ view: NSView, context: Context) {}
}
