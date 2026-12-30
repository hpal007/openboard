import AppKit
import SwiftUI

/// Slides the sidebar from one project's page to the next, like Arc's Spaces: a two-finger swipe in the
/// sidebar drags the pages and the theme colors under the fingers, and a click on a project icon plays
/// the same slide. The mouse's back and forward buttons over the sidebar slide to the previous and next
/// project too. The model's current project is the page at `offset`; the neighbor page sits one
/// sidebar width to its left or right.
///
/// The content area switches projects when the page has all but landed: switching rebuilds the board,
/// which takes several frames, and earlier those would show as a stall in the slide. Until then the old
/// board stays as it is. The pages keep their own anchor until the spring has fully settled,
/// and only then become the new project's page at offset zero, so nothing on screen jumps.
///
/// Only small views read `offset` (the pages and the theme backgrounds), so a scroll event redraws
/// those and nothing else.
@Observable
final class SpacePager {
    /// Horizontal shift of the current page, in points.
    private(set) var offset: CGFloat = 0
    /// The project page beside the current one while a swipe or slide is under way.
    private(set) var neighborID: String?
    /// Which side the neighbor sits on: +1 right, -1 left.
    private(set) var neighborSide: CGFloat = 1
    /// The neighbor once it is more than halfway in, so its light or dark look takes over the sidebar.
    private(set) var leadingID: String?
    /// The project the pages are anchored on during a slide, while the model may already show the target.
    private(set) var anchorID: String?
    @ObservationIgnored var width: CGFloat = 250
    /// The page after the last project: a "+" page, or the New Project form once it is open.
    static let draftID = "new-project"

    /// The project whose page sits at `offset`.
    func currentID(model: AppModel) -> String? {
        anchorID ?? (model.projectDraft != nil ? Self.draftID : model.spaceID)
    }

    /// How far the theme has blended from the current project toward the neighbor, 0 to 1.
    var progress: Double {
        guard neighborID != nil, width > 0 else { return 0 }
        return Double(min(1, abs(offset) / width))
    }

    /// Pages trail the fingers on a short spring. A fast swipe sends large jumps between events; the
    /// spring turns them into motion instead of letting the page teleport to the end.
    static let follow = Animation.interactiveSpring(response: 0.24, dampingFraction: 0.92)
    /// Release and snap-back take a set time however fast the fingers moved, so even a flick shows the
    /// whole slide. The more of the page is left to travel, the longer it takes.
    static func slideDuration(remaining fraction: CGFloat) -> Double {
        0.2 + 0.12 * Double(fraction.clamped(to: 0...1))
    }

    /// When the content switches, as a part of the slide's time: the page has about 1 % left to travel.
    private static let switchPoint = 0.8

    /// A click or shortcut slides the whole width.
    static let clickDuration = 0.26

    static func slide(duration: Double) -> Animation {
        .timingCurve(0.3, 0.55, 0.25, 1, duration: duration)
    }

    private enum Phase { case idle, undecided, horizontal, vertical }
    @ObservationIgnored private var phase = Phase.idle
    @ObservationIgnored private var travel = CGSize.zero
    @ObservationIgnored private var fingers: CGFloat = 0
    @ObservationIgnored private var velocity: CGFloat = 0
    @ObservationIgnored private var swallowsMomentum = false
    @ObservationIgnored private var generation = 0
    /// The project a running slide will switch to when it comes to rest.
    @ObservationIgnored private var pendingTarget: String?

    // MARK: Clicks and commands

    /// Slides to `targetID`, from the right when it comes later in the sidebar order.
    func show(_ targetID: String, model: AppModel) {
        finishPending(model: model)
        guard let currentID = currentID(model: model), targetID != currentID else {
            model.landPager(on: targetID)
            return
        }
        let ids = model.projects.map(\.id) + [Self.draftID]
        let forward = (ids.firstIndex(of: targetID) ?? 0) > (ids.firstIndex(of: currentID) ?? 0)
        withoutAnimation {
            setNeighbor(targetID, side: forward ? 1 : -1)
            offset = 0
        }
        slide(to: targetID, model: model)
    }

    /// The project before or after the current one, if there is one.
    func showAdjacent(_ step: Int, model: AppModel) {
        guard let id = adjacentID(step, model: model) else { return }
        show(id, model: model)
    }

    /// The page `step` places away. Swipes may go one past the last project, to the "+" page.
    func adjacentID(_ step: Int, model: AppModel, allowsNew: Bool = false) -> String? {
        let ids = model.projects.map(\.id) + (model.projectDraft != nil || allowsNew ? [Self.draftID] : [])
        guard let currentID = pendingTarget ?? currentID(model: model), let index = ids.firstIndex(of: currentID) else { return nil }
        let next = index + step
        return ids.indices.contains(next) ? ids[next] : nil
    }

    /// Puts the pages in a given state without animation, for snapshots.
    /// Keeps the pages on `id` while the model changes under them, until the next slide lands.
    func hold(_ id: String?) {
        withoutAnimation { anchorID = id }
    }

    func pose(neighbor: String?, side: CGFloat, offset: CGFloat) {
        withoutAnimation {
            setNeighbor(neighbor, side: side)
            self.offset = offset
            updateLeading()
        }
    }

    // MARK: Trackpad and mouse buttons

    /// Takes a scroll or mouse button event from the sidebar's window. Returns `true` when the pager used
    /// it, so the scroll view under the pointer doesn't scroll too. `inside` says whether the pointer is
    /// over the sidebar; only gestures and clicks that start there count. The back and forward buttons
    /// slide one project at a time, with the same setting as the swipe.
    func handle(_ event: NSEvent, inside: Bool, model: AppModel) -> Bool {
        if event.type == .otherMouseDown {
            // Buttons count from 0: 3 is back, 4 is forward.
            guard inside, model.defaults.bool(forKey: SettingKey.swipeBetweenProjects),
                  event.buttonNumber == 3 || event.buttonNumber == 4 else { return false }
            showAdjacent(event.buttonNumber == 3 ? -1 : 1, model: model)
            return true
        }
        guard event.hasPreciseScrollingDeltas else { return false }
        if !event.momentumPhase.isEmpty {
            let swallows = swallowsMomentum
            if event.momentumPhase.contains(.ended) || event.momentumPhase.contains(.cancelled) {
                swallowsMomentum = false
            }
            return swallows
        }
        // Finger motion, whatever the natural scrolling setting, along the pages: `offset` is mirrored where
        // the next page is on the left.
        let dx = (event.isDirectionInvertedFromDevice ? event.scrollingDeltaX : -event.scrollingDeltaX)
            * NSUserInterfaceLayoutDirection.forward
        if event.phase.contains(.began) || event.phase.contains(.mayBegin) {
            phase = inside && model.defaults.bool(forKey: SettingKey.swipeBetweenProjects) ? .undecided : .idle
            travel = .zero
            swallowsMomentum = false
            return false
        }
        if event.phase.contains(.changed) {
            switch phase {
            case .undecided:
                travel.width += dx
                travel.height += event.scrollingDeltaY
                guard abs(travel.width) + abs(travel.height) >= 6 else { return false }
                if abs(travel.width) > abs(travel.height) * 1.5 {
                    phase = .horizontal
                    begin(model: model)
                    drag(to: travel.width, model: model)
                    return true
                }
                phase = .vertical
                return false
            case .horizontal:
                velocity = velocity * 0.5 + dx * 0.5
                drag(to: fingers + dx, model: model)
                return true
            case .idle, .vertical:
                return false
            }
        }
        if event.phase.contains(.ended) || event.phase.contains(.cancelled) {
            let wasHorizontal = phase == .horizontal
            phase = .idle
            guard wasHorizontal else { return false }
            swallowsMomentum = true
            finish(cancelled: event.phase.contains(.cancelled), model: model)
            return true
        }
        return false
    }

    /// Lands a slide still under way, so a new swipe starts from a page at rest.
    private func begin(model: AppModel) {
        finishPending(model: model)
        generation += 1
        withoutAnimation {
            offset = 0
            setNeighbor(nil, side: neighborSide)
            updateLeading()
        }
        fingers = 0
        velocity = 0
    }

    /// Follows the fingers. Past the first or last project the page gives way with resistance.
    private func drag(to newFingers: CGFloat, model: AppModel) {
        fingers = newFingers
        let side: CGFloat = fingers < 0 ? 1 : -1
        let neighbor = fingers == 0 ? nil : adjacentID(Int(side), model: model, allowsNew: true)
        let target = neighbor == nil
            ? (fingers < 0 ? -rubberBand(-fingers) : rubberBand(fingers))
            : (fingers < 0 ? -resisted(-fingers) : resisted(fingers))
        withoutAnimation {
            setNeighbor(neighbor, side: side)
        }
        withAnimation(Self.follow) {
            offset = target
            updateLeading()
        }
    }

    /// The page follows the fingers one to one for the first part of the way, then gives way, so the
    /// release always has a good part of the slide left to show. Tops out near two thirds.
    private func resisted(_ distance: CGFloat) -> CGFloat {
        let free = width * 0.45
        let distance = min(distance, width)
        return distance <= free ? distance : free + (distance - free) * 0.4
    }

    private func rubberBand(_ distance: CGFloat) -> CGFloat {
        let limit = width * 0.12
        return limit * (1 - 1 / (distance / limit * 0.55 + 1))
    }

    private func finish(cancelled: Bool, model: AppModel) {
        let flicked = abs(velocity) > 4 && (velocity < 0) == (offset < 0)
        let passed = abs(offset) > width * 0.3
        if !cancelled, let target = neighborID, passed || flicked {
            slide(to: target, model: model, duration: Self.slideDuration(remaining: 1 - abs(offset) / max(1, width)))
        } else {
            snapBack()
        }
    }

    /// Glides the neighbor into place. The content area switches when the page is most of the way there; the
    /// pages hand over once the spring has settled.
    private func slide(to target: String, model: AppModel, duration: Double = SpacePager.clickDuration) {
        if anchorID == nil {
            let current = currentID(model: model)
            withoutAnimation { anchorID = current }
        }
        pendingTarget = target
        generation += 1
        let sliding = generation
        withAnimation(Self.slide(duration: duration)) {
            offset = -neighborSide * width
            leadingID = target
        }
        after(duration * Self.switchPoint, generation: sliding) {
            guard self.pendingTarget == target, target != Self.draftID else { return }
            self.withoutAnimation { model.destination = .project(target) }
        }
        after(duration + 0.02, generation: sliding) {
            self.finishPending(model: model)
        }
    }

    private func snapBack() {
        generation += 1
        let settling = generation
        let duration = Self.slideDuration(remaining: abs(offset) / max(1, width))
        withAnimation(Self.slide(duration: duration)) {
            offset = 0
            leadingID = nil
        }
        after(duration + 0.02, generation: settling) {
            self.withoutAnimation { self.setNeighbor(nil, side: self.neighborSide) }
        }
    }

    /// Switches to the project a slide was heading for, with the pages at rest on it.
    func finishPending(model: AppModel) {
        guard let target = pendingTarget else { return }
        pendingTarget = nil
        generation += 1
        withoutAnimation {
            model.landPager(on: target)
            anchorID = nil
            offset = 0
            setNeighbor(nil, side: neighborSide)
            leadingID = nil
        }
    }

    private func updateLeading() {
        let leading = progress > 0.5 ? neighborID : nil
        if leading != leadingID { leadingID = leading }
    }

    /// Writes only real changes: every write to an observed property redraws its readers.
    private func setNeighbor(_ id: String?, side: CGFloat) {
        if neighborID != id { neighborID = id }
        if neighborSide != side { neighborSide = side }
    }

    /// Runs `action` once the slide has had `seconds` to play, unless a newer slide or swipe took over.
    /// Timing curves end exactly on time, so this is when the page is at rest. (SwiftUI's animation
    /// completion with `.removed` doesn't reliably fire here.)
    private func after(_ seconds: Double, generation expected: Int, _ action: @escaping () -> Void) {
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard let self, self.generation == expected else { return }
            action()
        }
    }

    private func withoutAnimation(_ changes: () -> Void) {
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction, changes)
    }
}

/// Hands the window's scroll and mouse button events to the pager, with whether the pointer is over this view.
/// The view itself never takes clicks.
struct SwipeCatcher: NSViewRepresentable {
    let handle: (NSEvent, Bool) -> Bool

    func makeNSView(context: Context) -> CatcherView {
        let view = CatcherView()
        view.handle = handle
        return view
    }

    func updateNSView(_ view: CatcherView, context: Context) {
        view.handle = handle
    }

    static func dismantleNSView(_ view: CatcherView, coordinator: ()) {
        view.stopMonitoring()
    }

    final class CatcherView: NSView {
        var handle: ((NSEvent, Bool) -> Bool)?
        private var monitor: Any?

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            stopMonitoring()
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.scrollWheel, .otherMouseDown]) { [weak self] event in
                guard let self, let window = self.window, event.window === window else { return event }
                let inside = self.bounds.contains(self.convert(event.locationInWindow, from: nil))
                return self.handle?(event, inside) == true ? nil : event
            }
        }

        func stopMonitoring() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
        }
    }
}
