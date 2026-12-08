import AppKit
import SwiftUI

/// Keeps the sidebar of the `NavigationSplitView` it sits in from folding away when its divider is
/// dragged in. With its width fixed (`navigationSplitViewColumnWidth` min = max), the divider then
/// doesn't move at all. SwiftUI leaves the AppKit split view item collapsible and turns that back on
/// as it updates, so this watches the item and turns it off again each time.
struct FixedSidebar: NSViewRepresentable {
    final class Probe: NSView {
        private var collapsing: NSKeyValueObservation?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            // The split view is built in the same pass; look for it once it's in the window.
            DispatchQueue.main.async { [weak self] in self?.holdSidebar() }
        }

        private func holdSidebar() {
            guard collapsing == nil,
                  let split = window?.contentView.flatMap(Self.splitView(in:)),
                  let sidebar = (split.delegate as? NSSplitViewController)?.splitViewItems.first
            else { return }
            sidebar.canCollapse = false
            collapsing = sidebar.observe(\.canCollapse) { item, _ in
                if item.canCollapse { item.canCollapse = false }
            }
        }

        private static func splitView(in view: NSView) -> NSSplitView? {
            if let split = view as? NSSplitView { return split }
            return view.subviews.lazy.compactMap(splitView(in:)).first
        }
    }

    func makeNSView(context: Context) -> NSView {
        Probe()
    }

    func updateNSView(_ view: NSView, context: Context) {}
}
