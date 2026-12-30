import AppKit
import SwiftUI

extension View {
    /// Like SwiftUI's `popover(isPresented:arrowEdge:content:)`, but an AppKit `NSPopover` that lets go of
    /// its content when it closes. SwiftUI's keeps every popover it ever showed alive (window, views, and
    /// state, 1 to 3 MB each), so opening one again and again slowly filled memory.
    /// With `fades` it only fades in and out, without the system's zoom, for tips; a click on the anchor
    /// then leaves closing it to the anchor.
    func appKitPopover(
        isPresented: Binding<Bool>, arrowEdge: Edge = .top, fades: Bool = false,
        @ViewBuilder content: @escaping () -> some View
    ) -> some View {
        background(PopoverAnchor(isPresented: isPresented, edge: arrowEdge, fades: fades, content: content))
    }
}

private struct PopoverAnchor<Content: View>: NSViewRepresentable {
    @Binding var isPresented: Bool
    let edge: Edge
    let fades: Bool
    let content: () -> Content

    func makeCoordinator() -> PopoverCoordinator { PopoverCoordinator() }

    func makeNSView(context: Context) -> NSView { NSView() }

    func updateNSView(_ view: NSView, context: Context) {
        let coordinator = context.coordinator
        coordinator.close = { isPresented = false }
        if isPresented {
            if let hosting = coordinator.popover?.contentViewController as? NSHostingController<AnyView> {
                hosting.rootView = root
                coordinator.fadeBackIn()
            } else {
                // Once the anchor is laid out and in the window.
                DispatchQueue.main.async { coordinator.show(root, from: view, edge: edge.rectEdge, fades: fades) }
            }
        } else {
            coordinator.dismiss()
        }
    }

    static func dismantleNSView(_ view: NSView, coordinator: PopoverCoordinator) {
        coordinator.popover?.close()
    }

    /// The popover's content with what the main window's content gets from the app.
    private var root: AnyView {
        AnyView(content().modifier(Themed()).defaultAppStorage(Launch.defaults))
    }
}

/// Owns the open popover for `PopoverAnchor`. Kept outside the generic view: nested in it, Swift 6.3's
/// optimizer crashed on its deinit (signal 11 in EarlyPerfInliner), which broke the release build.
private final class PopoverCoordinator: NSObject, NSPopoverDelegate {
    var popover: NSPopover?
    var close: () -> Void = {}
    private var fades = false
    private var isFadingOut = false
    private weak var anchor: NSView?

    func show(_ root: AnyView, from view: NSView, edge: NSRectEdge, fades: Bool) {
        guard popover == nil, view.window != nil else { return }
        let popover = NSPopover()
        popover.behavior = .transient
        popover.animates = !fades
        popover.delegate = self
        let hosting = NSHostingController(rootView: root)
        hosting.sizingOptions = .preferredContentSize
        popover.contentViewController = hosting
        self.popover = popover
        self.fades = fades
        isFadingOut = false
        anchor = view
        popover.show(relativeTo: view.bounds, of: view, preferredEdge: edge)
        if fades {
            window?.alphaValue = 0
            fade(to: 1)
        }
    }

    func dismiss() {
        guard fades, window != nil else {
            popover?.close()
            return
        }
        guard !isFadingOut else { return }
        isFadingOut = true
        fade(to: 0)
    }

    /// Wanted again while it was fading out.
    func fadeBackIn() {
        guard isFadingOut else { return }
        isFadingOut = false
        fade(to: 1)
    }

    private static let fadeDuration = 0.15
    private var fading: Task<Void, Never>?
    private var window: NSWindow? { popover?.contentViewController?.view.window }

    /// From how clear the popover is now to `alpha`, then closes it when that's 0. Steps of its own:
    /// AppKit's animation (`animator()`) counts from the window's last redraw, so a tip that had been up
    /// for a while was gone in one frame.
    private func fade(to alpha: CGFloat) {
        fading?.cancel()
        guard let window else { return }
        let from = window.alphaValue
        let start = ProcessInfo.processInfo.systemUptime
        fading = Task { @MainActor [weak self] in
            var progress = 0.0
            while progress < 1 {
                try? await Task.sleep(for: .milliseconds(8))
                if Task.isCancelled { return }
                progress = min((ProcessInfo.processInfo.systemUptime - start) / Self.fadeDuration, 1)
                window.alphaValue = from + (alpha - from) * progress
            }
            if alpha == 0 { self?.popover?.close() }
        }
    }

    /// A click elsewhere (`.transient`) or Esc closes a popover at once, so a fading one says no and fades.
    func popoverShouldClose(_ popover: NSPopover) -> Bool {
        guard fades else { return true }
        if let event = NSApp.currentEvent, event.type == .leftMouseDown, let anchor, event.window === anchor.window,
           anchor.bounds.contains(anchor.convert(event.locationInWindow, from: nil)) {
            return false
        }
        close()
        dismiss()
        return false
    }

    func popoverDidClose(_ notification: Notification) {
        fading?.cancel()
        popover?.contentViewController = nil
        popover?.delegate = nil
        popover = nil
        close()
    }
}

private extension Edge {
    /// The anchor's side the popover opens on (AppKit views count y from the bottom).
    @MainActor var rectEdge: NSRectEdge {
        switch self {
        case .top: .maxY
        case .bottom: .minY
        case .leading: NSUserInterfaceLayoutDirection.forward > 0 ? .minX : .maxX
        case .trailing: NSUserInterfaceLayoutDirection.forward > 0 ? .maxX : .minX
        }
    }
}
