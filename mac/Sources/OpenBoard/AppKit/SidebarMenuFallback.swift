import AppKit
import SwiftUI

/// Makes a right-click (or Control-click) in the sidebar always open a menu. SwiftUI's context menus
/// show first, as usual; when a click brings none up (they could stop answering after a while), this
/// shows the current project's menu without Archive or Delete.
struct SidebarMenuFallback: NSViewRepresentable {
    let menu: () -> NSMenu?

    func makeNSView(context: Context) -> Watcher {
        let view = Watcher()
        view.makeMenu = menu
        return view
    }

    func updateNSView(_ view: Watcher, context: Context) {
        view.makeMenu = menu
    }

    static func dismantleNSView(_ view: Watcher, coordinator: ()) {
        view.stopWatching()
    }

    final class Watcher: NSView {
        var makeMenu: (() -> NSMenu?)?
        private var monitor: Any?
        private var menuObserver: NSObjectProtocol?
        /// Set when any menu starts tracking, so a click SwiftUI answered isn't answered twice.
        private var menuOpened = false

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            stopWatching()
            guard window != nil else { return }
            menuObserver = NotificationCenter.default.addObserver(
                forName: NSMenu.didBeginTrackingNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.menuOpened = true }
            }
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.rightMouseDown, .leftMouseDown]) { [weak self] event in
                guard let self, let window = self.window, event.window === window,
                      event.type == .rightMouseDown || event.modifierFlags.contains(.control),
                      self.bounds.contains(self.convert(event.locationInWindow, from: nil))
                else { return event }
                self.menuOpened = false
                // SwiftUI handles the click first; check once it has had its turn.
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.12) { [weak self] in
                    guard let self, !self.menuOpened, self.window != nil, let menu = self.makeMenu?() else { return }
                    NSMenu.popUpContextMenu(menu, with: event, for: self)
                }
                // SwiftUI can skip the row menu on Control-click. Send it through
                // the same hit testing as a right-click so the row's own menu takes priority.
                guard event.type == .leftMouseDown else { return event }
                return NSEvent.mouseEvent(
                    with: .rightMouseDown, location: event.locationInWindow,
                    modifierFlags: event.modifierFlags.subtracting(.control), timestamp: event.timestamp,
                    windowNumber: event.windowNumber, context: nil, eventNumber: event.eventNumber,
                    clickCount: event.clickCount, pressure: event.pressure
                ) ?? event
            }
        }

        func stopWatching() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            if let menuObserver { NotificationCenter.default.removeObserver(menuObserver) }
            monitor = nil
            menuObserver = nil
        }
    }
}

/// Runs a closure for an AppKit menu item; the item keeps it alive as its represented object.
private final class MenuAction: NSObject {
    let run: () -> Void

    init(_ run: @escaping () -> Void) { self.run = run }

    @objc func fire() { run() }

    static func item(_ title: String, _ run: @escaping () -> Void) -> NSMenuItem {
        let action = MenuAction(run)
        let item = NSMenuItem(title: title, action: #selector(fire), keyEquivalent: "")
        item.target = action
        item.representedObject = action
        return item
    }
}

extension AppModel {
    /// The project menu for the page the sidebar shows, plus New Project; none on the New Project page.
    func sidebarFallbackMenu() -> NSMenu? {
        guard projectDraft == nil, let project = spaceProject else { return nil }
        let menu = NSMenu()
        let items = ProjectMenu.items(model: self, project: project, forFallback: true)
        for item in items + [nil, .init(title: String(localized: "New Project…")) { self.beginNewProject() }] {
            menu.addItem(item.map { MenuAction.item($0.title, $0.action) } ?? .separator())
        }
        return menu
    }
}
