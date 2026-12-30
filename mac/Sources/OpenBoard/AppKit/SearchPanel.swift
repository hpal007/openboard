import AppKit
import SwiftUI

/// The ⌘K panel's window: a transparent child of the main window with the panel's card in it, so long
/// results reach past the main window's edge instead of being cut off there. The card is dragged by its
/// search row or its footer, snaps to where it first opens, and opens again where it was left.
struct SearchPanelHost<Card: View>: NSViewRepresentable {
    let isOpen: Bool
    let defaults: UserDefaults
    let close: () -> Void
    @ViewBuilder let card: (SearchPanelState) -> Card

    func makeCoordinator() -> SearchPanelController { SearchPanelController() }

    func makeNSView(context: Context) -> SearchPanelAnchor {
        let view = SearchPanelAnchor()
        view.controller = context.coordinator
        context.coordinator.anchor = view
        return view
    }

    func updateNSView(_ view: SearchPanelAnchor, context: Context) {
        let controller = context.coordinator
        controller.defaults = defaults
        controller.close = close
        guard isOpen != controller.isOpen else { return }
        if isOpen {
            controller.open { state in
                AnyView(SearchPanelCard(state: state) { card(state) }.modifier(Themed()).defaultAppStorage(defaults))
            }
        } else {
            controller.dismiss()
        }
    }

    static func dismantleNSView(_ view: SearchPanelAnchor, coordinator: SearchPanelController) {
        coordinator.dismiss()
        coordinator.finish()
    }
}

/// Covers the main window below its title bar: what the panel is centered on. Outside the generic view, like
/// `PopoverCoordinator`: nested in it, Swift 6.3's optimizer crashed on its deinit and broke the release build.
final class SearchPanelAnchor: NSView {
    weak var controller: SearchPanelController?
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    override func layout() {
        super.layout()
        controller?.place()
    }
}

/// The card in its transparent window, with room around it for the shadow.
private struct SearchPanelCard<Card: View>: View {
    let state: SearchPanelState
    @ViewBuilder let card: Card

    var body: some View {
        card
            .frame(width: SearchPanelPlace.width)
            // Its own height, also while the window still has the one for the results before.
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { state.cardHeight = $0 }
            .scaleEffect(state.isShown ? 1 : 0.98, anchor: .top)
            .opacity(state.isShown ? 1 : 0)
            .padding(.top, SearchPanelController.margin)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .ignoresSafeArea()
            .onAppear { withAnimation(.snappy(duration: 0.18)) { state.isShown = true } }
    }
}

/// What the card and its window tell each other.
@Observable
final class SearchPanelState {
    var isShown = false
    @ObservationIgnored var cardHeight: CGFloat = 0 { didSet { if cardHeight != oldValue { onResize() } } }
    /// The two parts that drag the panel.
    @ObservationIgnored var headerHeight: CGFloat = 0
    @ObservationIgnored var footerHeight: CGFloat = 0
    @ObservationIgnored var onResize: () -> Void = {}
}

/// Where the card goes, in screen coordinates (y grows upward).
nonisolated struct SearchPanelPlace {
    static let width: CGFloat = 640
    /// How close a drag comes to the starting place before it snaps there, on each axis by itself.
    static let snapDistance: CGFloat = 12

    /// The main window, and the part of it below the title bar, which the card is centered on.
    let window: CGRect
    let area: CGRect
    /// The screen without the menu bar and the Dock.
    let screen: CGRect
    let cardHeight: CGFloat
    let headerHeight: CGFloat

    /// The card's top left corner where it opens at first.
    var home: CGPoint { CGPoint(x: area.midX - Self.width / 2, y: area.maxY - 70) }

    /// The card's top left corner for a distance from `home`. The search row stays over the main window; the
    /// results may hang below it, down to the bottom of the screen, where the card moves up to fit.
    func topLeft(offset: CGSize) -> CGPoint {
        var x = home.x + offset.width, y = home.y + offset.height
        x = window.width < Self.width ? home.x : min(max(x, window.minX), window.maxX - Self.width)
        y = min(max(y, window.minY + headerHeight), window.maxY)
        x = max(min(x, screen.maxX - Self.width), screen.minX)
        y = min(max(y, screen.minY + cardHeight), screen.maxY)
        return CGPoint(x: x, y: y)
    }

    /// The offset a drag to `offset` leaves: 0 where it snapped, else what the card's limits allow.
    func dragged(to offset: CGSize) -> CGSize {
        let snapsX = abs(offset.width) < Self.snapDistance, snapsY = abs(offset.height) < Self.snapDistance
        let place = topLeft(offset: CGSize(width: snapsX ? 0 : offset.width, height: snapsY ? 0 : offset.height))
        return CGSize(width: snapsX ? 0 : place.x - home.x, height: snapsY ? 0 : place.y - home.y)
    }
}

final class SearchPanelController: NSObject {
    /// Room for the shadow around the card.
    static let margin: CGFloat = 80
    /// The window's size until the card is measured.
    private static let size = NSSize(width: SearchPanelPlace.width + 2 * margin, height: 700)

    weak var anchor: NSView?
    var defaults: UserDefaults = .standard
    var close: () -> Void = {}
    private(set) var isOpen = false
    private var panel: SearchPanel?
    private var state = SearchPanelState()
    private var offset = CGSize.zero

    func open(_ root: (SearchPanelState) -> AnyView) {
        finish()
        isOpen = true
        #if TEST_TOOLS
        Self.current = self
        #endif
        offset = NSSizeFromString(defaults.string(forKey: SettingKey.searchPanelOffset) ?? "")
        state = SearchPanelState()
        state.onResize = { [weak self] in self?.place() }
        let panel = SearchPanel(contentRect: NSRect(origin: .zero, size: Self.size), styleMask: .borderless, backing: .buffered, defer: true)
        let hosting = NSHostingView(rootView: root(state))
        hosting.sizingOptions = []
        panel.contentView = hosting
        panel.onMouseDown = { [weak self] in self?.mouseDown($0) ?? false }
        panel.onClose = { [weak self] in self?.close() }
        self.panel = panel
        // Not while SwiftUI updates its views, and once the anchor is in its window.
        DispatchQueue.main.async { [weak self] in self?.show(panel) }
    }

    private func show(_ panel: SearchPanel) {
        guard isOpen, self.panel === panel, let main = anchor?.window else { return }
        // A field being edited in the main window saves, as when search was inside that window.
        main.makeFirstResponder(nil)
        panel.contentView?.layoutSubtreeIfNeeded()
        place()
        main.addChildWindow(panel, ordered: .above)
        panel.makeKeyAndOrderFront(nil)
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(place), name: NSWindow.didResizeNotification, object: main)
        center.addObserver(self, selector: #selector(place), name: NSWindow.didMoveNotification, object: main)
        center.addObserver(self, selector: #selector(place), name: NSWindow.didChangeScreenNotification, object: main)
        center.addObserver(self, selector: #selector(mainTookOver), name: NSWindow.didBecomeKeyNotification, object: main)
    }

    /// Fades the panel out and gives the main window the keyboard back.
    func dismiss() {
        guard isOpen else { return }
        isOpen = false
        NotificationCenter.default.removeObserver(self)
        guard let panel else { return }
        panel.ignoresMouseEvents = true
        if panel.isKeyWindow { panel.parent?.makeKey() }
        withAnimation(.snappy(duration: 0.18)) { state.isShown = false }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
            if self?.panel === panel { self?.finish() }
        }
    }

    func finish() {
        guard let panel else { return }
        panel.parent?.removeChildWindow(panel)
        panel.orderOut(nil)
        panel.contentView = nil
        self.panel = nil
    }

    /// A click on the main window, beside the panel, closes it. When macOS picks that window by itself, as on
    /// the way back from another app, the panel takes the keyboard again.
    @objc private func mainTookOver() {
        let event = NSApp.currentEvent
        let isClick = event?.type == .leftMouseDown || event?.type == .rightMouseDown
        let isOnMain = isClick && event?.window === anchor?.window
        DispatchQueue.main.async { [weak self] in
            guard let self, isOpen else { return }
            if isOnMain { close() } else { panel?.makeKey() }
        }
    }

    private var geometry: SearchPanelPlace? {
        guard let anchor, let main = anchor.window, let screen = (main.screen ?? NSScreen.main)?.visibleFrame else { return nil }
        return SearchPanelPlace(window: main.frame, area: main.convertToScreen(anchor.convert(anchor.bounds, to: nil)), screen: screen,
                                cardHeight: state.cardHeight, headerHeight: state.headerHeight)
    }

    #if TEST_TOOLS
    /// The open panel's, for the snapshot checks.
    static weak var current: SearchPanelController?

    var cardFrame: CGRect {
        guard let panel else { return .zero }
        return CGRect(x: panel.frame.minX + Self.margin, y: panel.frame.maxY - Self.margin - state.cardHeight,
                      width: SearchPanelPlace.width, height: state.cardHeight)
    }
    #endif

    @objc func place() {
        guard isOpen, let panel, let corner = geometry?.topLeft(offset: offset) else { return }
        // Only as tall as the card, and not past the screen: a window that lies mostly on the display below
        // belongs to that one, and macOS moves it.
        let top = (corner.y + Self.margin).rounded()
        let height = state.cardHeight > 0 ? state.cardHeight + 2 * Self.margin : Self.size.height
        let bottom = max((top - height).rounded(), (anchor?.window?.screen ?? NSScreen.main)?.frame.minY ?? -.infinity)
        let frame = NSRect(x: (corner.x - Self.margin).rounded(), y: bottom, width: Self.size.width, height: top - bottom)
        if panel.frame != frame { panel.setFrame(frame, display: true) }
    }

    /// Moves the card to a distance from its starting place, with a tap of the trackpad as it snaps there.
    func drag(to wanted: CGSize) {
        guard let geometry else { return }
        let old = offset
        offset = geometry.dragged(to: wanted)
        if (offset.width == 0 && old.width != 0) || (offset.height == 0 && old.height != 0) {
            NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
        }
        place()
    }

    func endDrag() {
        defaults.set(NSStringFromSize(offset), forKey: SettingKey.searchPanelOffset)
    }

    /// Takes a press that drags the panel, or one beside the card. A press that never moves goes on to the
    /// field or button under it, and so does one on typed text, which selects.
    private func mouseDown(_ event: NSEvent) -> Bool {
        guard let panel, let geometry, NSRect(origin: .zero, size: panel.frame.size).contains(event.locationInWindow) else { return false }
        let x = event.locationInWindow.x - Self.margin
        let y = panel.frame.height - Self.margin - event.locationInWindow.y
        guard (0...SearchPanelPlace.width).contains(x), (0...state.cardHeight).contains(y) else {
            close()
            return true
        }
        guard y < state.headerHeight || y > state.cardHeight - state.footerHeight, !isOnText(event) else { return false }
        // From where the card is, which near the bottom of the screen may be above its own place.
        let corner = geometry.topLeft(offset: offset)
        let first = CGSize(width: corner.x - geometry.home.x, height: corner.y - geometry.home.y)
        let start = Self.pointer(event)
        var isMoving = false
        while let next = panel.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if next.type == .leftMouseUp {
                guard isMoving else {
                    NSApp.postEvent(next, atStart: true)
                    return false
                }
                break
            }
            let now = Self.pointer(next)
            let moved = CGSize(width: now.x - start.x, height: start.y - now.y)
            if !isMoving, hypot(moved.width, moved.height) < 3 { continue }
            if !isMoving {
                isMoving = true
                NSCursor.closedHand.push()
            }
            drag(to: CGSize(width: first.width + moved.width, height: first.height + moved.height))
        }
        NSCursor.pop()
        endDrag()
        return true
    }

    /// Where on the screen an event happened, y growing downward. Its place in the window would change with the window.
    private static func pointer(_ event: NSEvent) -> CGPoint { event.cgEvent?.location ?? .zero }

    private func isOnText(_ event: NSEvent) -> Bool {
        guard let panel, let editor = panel.firstResponder as? NSTextView, !editor.string.isEmpty else { return false }
        let text = editor.firstRect(forCharacterRange: NSRange(location: 0, length: (editor.string as NSString).length), actualRange: nil)
        return text.insetBy(dx: -6, dy: -6).contains(panel.convertPoint(toScreen: event.locationInWindow))
    }
}

/// Takes the keyboard without a title bar; the main window stays the main one.
final class SearchPanel: NSPanel {
    var onMouseDown: (NSEvent) -> Bool = { _ in false }
    var onClose: () -> Void = {}

    override init(contentRect: NSRect, styleMask style: NSWindow.StyleMask, backing: NSWindow.BackingStoreType, defer flag: Bool) {
        super.init(contentRect: contentRect, styleMask: style, backing: backing, defer: flag)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        isRestorable = false
        animationBehavior = .none
        collectionBehavior = [.fullScreenAuxiliary, .ignoresCycle]
        title = String(localized: "Search")
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown, onMouseDown(event) { return }
        super.sendEvent(event)
    }

    override func cancelOperation(_ sender: Any?) { onClose() }

    /// ⌘W closes the panel, not the window under it.
    override func performClose(_ sender: Any?) { onClose() }
    override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        item.action == #selector(performClose(_:)) || super.validateMenuItem(item)
    }
}

/// The card's surface. Liquid Glass sees only its own window, and in this transparent one it came out a flat
/// gray, so the blur of what lies behind the window stands in for it. Solid stays solid.
struct SearchPanelSurface: ViewModifier {
    @AppStorage(SettingKey.interfaceStyle) private var style: SurfaceStyle = .glass
    static let cornerRadius: CGFloat = 18

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: Self.cornerRadius, style: .continuous)
        if style == .solid {
            content.liquidGlass(in: shape)
                .shadow(color: .black.opacity(0.25), radius: 30, y: 12)
        } else {
            content
                // Enough of the window's own color that text reads as well as on the page.
                .background(shape.fill(Color(nsColor: .windowBackgroundColor).opacity(0.6)))
                .background(BehindWindowBlur())
                .background {
                    // The blur casts no shadow of its own: this is a shape's, without the shape.
                    shape.shadow(color: .black.opacity(0.25), radius: 30, y: 12)
                        .overlay(shape.blendMode(.destinationOut))
                        .compositingGroup()
                }
                .overlay(shape.strokeBorder(.primary.opacity(0.12), lineWidth: 0.5))
        }
    }
}

private struct BehindWindowBlur: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = .popover
        view.blendingMode = .behindWindow
        view.state = .active
        // Only a mask image rounds a blur of what's behind the window; its middle stretches.
        let radius = SearchPanelSurface.cornerRadius, side = radius * 2 + 1
        let mask = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
            NSColor.black.setFill()
            NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius).fill()
            return true
        }
        mask.capInsets = NSEdgeInsets(top: radius, left: radius, bottom: radius, right: radius)
        mask.resizingMode = .stretch
        view.maskImage = mask
        return view
    }

    func updateNSView(_ view: NSVisualEffectView, context: Context) {}
}
