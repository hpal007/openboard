import AppKit
import OpenBoardCore
import SwiftUI

/// Where lanes, cards, and landing placeholders sit, in the board's coordinate space. Read while a card
/// is dragged and never observed, because it changes on every scroll.
final class BoardScrollMetrics {
    var geometry: ScrollGeometry?
}

struct BoardPlaceholder {
    let slot: Int
    let frame: CGRect
}

final class BoardGeometry {
    var orders: [String: BoardDropLayout] = [:]
    var viewports: [String: CGRect] = [:]
    var lanes: [String: CGRect] = [:]
    private(set) var cards: [String: CGRect] = [:]
    private var cardMeasurements: [String: [UUID: (generation: Int, frame: CGRect)]] = [:]
    private var nextGeneration = 0

    func measureCard(_ id: String, owner: UUID, frame: CGRect) {
        let generation = cardMeasurements[id]?[owner]?.generation ?? nextGeneration
        if cardMeasurements[id]?[owner] == nil { nextGeneration += 1 }
        cardMeasurements[id, default: [:]][owner] = (generation, frame)
        cards[id] = cardMeasurements[id]?.values.max { $0.generation < $1.generation }?.frame
    }

    func removeCard(_ id: String, owner: UUID) {
        cardMeasurements[id]?[owner] = nil
        cards[id] = cardMeasurements[id]?.values.max { $0.generation < $1.generation }?.frame
        if cardMeasurements[id]?.isEmpty == true { cardMeasurements[id] = nil }
    }

    var placeholders: [String: BoardPlaceholder] = [:]
}

/// Either animation or storage can finish first. Finish the visual handoff exactly once.
final class BoardDropCompletion {
    var animationFinished = false
    var result: Result<BoardMoveResult, Error>?
    private var finish: ((Result<BoardMoveResult, Error>) -> Void)?

    init(finish: @escaping (Result<BoardMoveResult, Error>) -> Void) { self.finish = finish }

    func finishIfReady() {
        guard animationFinished, let result, let finish else { return }
        self.finish = nil
        finish(result)
    }
}

/// The lifted card under the mouse. Kept apart from the model so a mouse move redraws only this card.
@Observable
final class DragPointer {
    var task: TaskItem?
    var size: CGSize = .zero
    var grabOffset: CGSize = .zero
    var location: CGPoint = .zero
    var isLifted = false
    /// Where the card glides after the mouse comes up: its landing slot, or back home.
    var landing: CGPoint?

    var origin: CGPoint {
        landing ?? CGPoint(x: location.x - grabOffset.width, y: location.y - grabOffset.height)
    }
}

/// Drags cards with a plain gesture instead of system drag and drop. The card stays a live view the
/// whole way, so on release it glides into the placeholder and hands over to the real card in the
/// same frame. System drag and drop drops its drag image the moment the mouse comes up, and the card
/// then reappears somewhere else, which reads as a jump.
final class BoardDrag: NSObject {
    let pointer = DragPointer()
    let geometry = BoardGeometry()
    #if TEST_TOOLS
    var testBoardFrame: CGRect = .zero
    var testEndCalls = 0
    #endif
    var viewportWidth: CGFloat = 0
    var scrollBy: ((CGFloat) -> Bool)?
    var scrollLaneBy: [String: (CGFloat) -> Bool] = [:]
    private var displayLink: CADisplayLink?
    private weak var model: AppModel?
    private var session = UUID()
    private var lastFrameTime: CFTimeInterval?
    private var origin: CGPoint = .zero
    private var retargetScheduled = false
    private var pendingDrop: TaskItem?
    private var pendingCompletion: BoardDropCompletion?

    /// A plain curve, not a spring: it ends exactly on time, so the real card takes over without a wait.
    private static let landingMotion = Animation.timingCurve(0.2, 0.9, 0.25, 1, duration: 0.17)
    private static let edgeZone: CGFloat = 64
    private static let maxScrollSpeed: CGFloat = 900

    var isActive: Bool {
        pointer.task != nil
    }

    /// Resolve the initial card once; subsequent events retain it even when its lazy row disappears.
    func update(location: CGPoint, start: CGPoint, model: AppModel) {
        guard let task = pointer.task ?? model.tasks.first(where: {
            geometry.cards[$0.id]?.contains(start) == true
                && geometry.viewports[$0.laneId]?.contains(start) == true
        }) else { return }
        update(task, location: location, start: start, model: model)
    }

    func update(_ task: TaskItem, location: CGPoint, start: CGPoint, model: AppModel) {
        if pointer.task == nil {
            guard pointer.landing == nil else { return }
            begin(task, at: start, model: model)
        }
        guard pointer.task?.id == task.id, pointer.landing == nil, model.dragging?.isLanding != true else { return }
        pointer.location = location
        retarget(model: model)
        updateAutoScroll(model: model)
    }

    func end(_ task: TaskItem, model: AppModel) {
        #if TEST_TOOLS
        testEndCalls += 1
        #endif
        guard pointer.task?.id == task.id, pointer.landing == nil, let dragging = model.dragging else { return }
        stopAutoScroll()
        if let target = dragging.target, let lane = model.lanes.first(where: { $0.id == target.laneID }) {
            model.dragging?.isLanding = true
            guard let placeholder = geometry.placeholders[lane.id], placeholder.slot == target.slot else {
                // A fast release can precede the placeholder's first layout. Continue from its
                // geometry callback instead of inventing a landing point or cancelling the drop.
                pendingDrop = task
                return
            }
            pendingDrop = nil
            let others = otherCards(in: lane, without: task.id, model: model)
            let all = model.tasks(in: lane).filter { $0.id != task.id }
            let index = target.slot < others.count
                ? all.firstIndex { $0.id == others[target.slot].id } ?? all.count : all.count
            let token = session
            let revision = model.taskRevision
            model.dragging?.isLanding = true
            // Start visual feedback before scheduling storage. Keep the placeholder and lifted card
            // until BOTH animation and persistence complete; no optimistic database state to undo.
            let completion = BoardDropCompletion { [self] result in
                switch result {
                case .success: break
                case .failure(let error):
                    model.errorMessage = error.userMessage
                }
                guard session == token else { return }
                pendingCompletion = nil
                switch result {
                case .success: finishLanding(task.id, model: model)
                case .failure: returnHome(task.id, model: model)
                }
            }
            pendingCompletion = completion
            glide(to: placeholder.frame.origin) {
                completion.animationFinished = true
                completion.finishIfReady()
            }
            Task {
                let result = await model.boardMoveWriter.move(task.id, to: lane.id, at: index)
                // Reflow as soon as the commit succeeds, concurrently with the remaining glide.
                // Only the visual handoff waits for both events; no second delayed lane animation.
                if case .success(let saved) = result {
                    model.settle(task.id)
                    withAnimation(Board.motion) { model.acceptBoardMove(saved, ifUnchangedSince: revision) }
                }
                completion.result = result
                completion.finishIfReady()
            }
        } else {
            returnHome(task.id, model: model)
        }
    }

    private func returnHome(_ taskID: String, model: AppModel) {
        let token = session
        withAnimation(Board.motion) {
            model.dragging?.target = nil
            model.dragging?.isLanding = true
        }
        glide(to: geometry.cards[taskID]?.origin ?? origin) { [self] in
            guard session == token else { return }
            finishLanding(taskID, model: model)
        }
    }

    /// The gesture was cut short (the window lost focus, the card went away): put the card back.
    func abandon(_ task: TaskItem, model: AppModel) {
        guard pointer.task?.id == task.id, pointer.landing == nil, model.dragging?.isLanding != true else { return }
        model.dragging?.target = nil
        end(task, model: model)
    }

    private func begin(_ task: TaskItem, at start: CGPoint, model: AppModel) {
        guard let frame = geometry.cards[task.id] else { return }
        session = UUID()
        origin = frame.origin
        geometry.placeholders = [:]
        pointer.task = task
        pointer.size = frame.size
        pointer.grabOffset = CGSize(width: start.x - frame.minX, height: start.y - frame.minY)
        pointer.isLifted = false
        model.selectedTaskID = nil
        withAnimation(Board.motion) {
            model.dragging = DraggedTask(taskID: task.id, height: frame.height)
        }
        Task { [pointer] in
            withAnimation(.smooth(duration: 0.16)) { pointer.isLifted = true }
        }
        NSCursor.closedHand.push()
        self.model = model
    }

    private func retarget(model: AppModel) {
        guard let dragging = model.dragging else { return }
        let target = target(at: pointer.location, dragging: dragging, model: model)
        if target != dragging.target {
            withAnimation(Board.motion) { model.dragging?.target = target }
        }
    }

    private func target(at location: CGPoint, dragging: DraggedTask, model: AppModel) -> DropTarget? {
        let reach = Board.laneSpacing / 2 + 1
        guard let lane = model.lanes.first(where: {
            geometry.lanes[$0.id]?.insetBy(dx: -reach, dy: 0).contains(location) ?? false
        }), let viewport = geometry.viewports[lane.id], let order = geometry.orders[lane.id]
        else { return nil }
        if let current = dragging.target, current.laneID == lane.id,
           let placeholder = geometry.placeholders[lane.id], placeholder.slot == current.slot,
           placeholder.frame.contains(location) { return current }
        guard let slot = order.slot(at: location.y, excluding: dragging.taskID,
                                    frames: geometry.cards, viewport: viewport) else { return nil }
        return DropTarget(laneID: lane.id, slot: slot)
    }

    private func glide(to point: CGPoint, then finish: @escaping () -> Void) {
        withAnimation(Self.landingMotion, completionCriteria: .removed) {
            pointer.landing = point
            pointer.isLifted = false
        } completion: {
            finish()
        }
    }

    /// The real card takes the lifted card's place without animating.
    private func finishLanding(_ taskID: String, model: AppModel) {
        model.settle(taskID)
        model.endDrag()
        reset()
    }

    private func reset() {
        stopAutoScroll()
        pendingDrop = nil
        pointer.task = nil
        pointer.landing = nil
        pointer.isLifted = false
        NSCursor.pop()
    }

    func measuredPlaceholder(_ frame: CGRect, laneID: String, slot: Int, model: AppModel) {
        geometry.placeholders[laneID] = BoardPlaceholder(slot: slot, frame: frame)
        if let task = pendingDrop, model.dragging?.target == DropTarget(laneID: laneID, slot: slot) {
            end(task, model: model)
        }
    }

    /// Scroll callbacks arrive with fresh geometry; a stationary pointer must still retarget.
    func scrolled(model: AppModel) {
        guard pointer.task != nil, pointer.landing == nil, model.dragging?.isLanding != true else { return }
        guard !retargetScheduled else { return }
        retargetScheduled = true
        Task { [weak self, weak model] in
            guard let self else { return }
            retargetScheduled = false
            guard let model, pointer.task != nil, pointer.landing == nil, model.dragging?.isLanding != true else { return }
            retarget(model: model)
            updateAutoScroll(model: model)
        }
    }

    func detach(model: AppModel) {
        session = UUID()
        // A disappearing view may never deliver its animation completion. The write still owns
        // publication, but it must not clear a subsequent drag or leave the cursor pushed.
        pendingCompletion?.animationFinished = true
        pendingCompletion?.finishIfReady()
        pendingCompletion = nil
        scrollBy = nil
        scrollLaneBy.removeAll()
        if pointer.task != nil {
            model.endDrag()
            reset()
        }
    }

    private func updateAutoScroll(model: AppModel) {
        self.model = model
        let velocity = scrollVelocity()
        guard velocity.dx != 0 || velocity.dy != 0 else { stopAutoScroll(); return }
        guard displayLink == nil, let screen = NSApp.keyWindow?.screen ?? NSScreen.main else { return }
        let link = screen.displayLink(target: self, selector: #selector(scrollFrame(_:)))
        let maximum = Float(screen.maximumFramesPerSecond)
        link.preferredFrameRateRange = CAFrameRateRange(minimum: min(60, maximum), maximum: maximum, preferred: maximum)
        lastFrameTime = nil
        displayLink = link
        link.add(to: .main, forMode: .common)
    }

    private func stopAutoScroll() {
        displayLink?.invalidate()
        displayLink = nil
        lastFrameTime = nil
    }

    @objc private func scrollFrame(_ link: CADisplayLink) {
        guard model != nil, pointer.task != nil, pointer.landing == nil else { stopAutoScroll(); return }
        let dt = min(link.targetTimestamp - (lastFrameTime ?? link.timestamp), 1.0 / 30)
        lastFrameTime = link.targetTimestamp
        let velocity = scrollVelocity()
        guard velocity.dx != 0 || velocity.dy != 0 else { stopAutoScroll(); return }
        var moved = false
        if velocity.dx != 0 { moved = scrollBy?(velocity.dx * dt) ?? false }
        if let laneID = laneUnderPointer(), velocity.dy != 0 {
            moved = (scrollLaneBy[laneID]?(velocity.dy * dt) ?? false) || moved
        }
        if !moved { stopAutoScroll() }
        // Scroll geometry callbacks do the hit test after the layout has moved.
    }

    private func laneUnderPointer() -> String? {
        geometry.viewports.first { $0.value.minX <= pointer.location.x && pointer.location.x <= $0.value.maxX }?.key
    }

    private func scrollVelocity() -> CGVector {
        let x = Self.edgeSpeed(pointer.location.x, lower: 0, upper: viewportWidth)
        let y = laneUnderPointer().flatMap { geometry.viewports[$0] }.map {
            Self.edgeSpeed(pointer.location.y, lower: $0.minY, upper: $0.maxY)
        } ?? 0
        return CGVector(dx: x, dy: y)
    }

    static func edgeSpeed(_ position: CGFloat, lower: CGFloat, upper: CGFloat) -> CGFloat {
        let zone = min(edgeZone, max(0, (upper - lower) / 2))
        guard zone > 0 else { return 0 }
        let depth: CGFloat
        if position < lower + zone { depth = -(lower + zone - position) / zone }
        else if position > upper - zone { depth = (position - upper + zone) / zone }
        else { return 0 }
        return max(-1, min(1, depth)) * maxScrollSpeed
    }

    private func otherCards(in lane: Lane, without taskID: String?, model: AppModel) -> [TaskItem] {
        let ids = geometry.orders[lane.id]?.ids ?? []
        let byID = Dictionary(uniqueKeysWithValues: model.tasks(in: lane).map { ($0.id, $0) })
        return ids.compactMap { $0 == taskID ? nil : byID[$0] }
    }

}

/// The card that follows the mouse, lifted a little, and settles flat as it lands.
struct LiftedCard: View {
    let model: AppModel
    let pointer: DragPointer

    var body: some View {
        if let task = pointer.task {
            TaskCard(
                task: task,
                identifier: model.identifier(of: task),
                labels: model.labels(of: task),
                module: model.module(of: task),
                isSelected: false
            )
            .frame(width: pointer.size.width)
            .shadow(color: .black.opacity(pointer.isLifted ? 0.2 : 0), radius: pointer.isLifted ? 16 : 0,
                    y: pointer.isLifted ? 10 : 0)
            .scaleEffect(pointer.isLifted ? 1.03 : 1)
            .rotationEffect(.degrees(pointer.isLifted ? 1.2 : 0))
            .offset(x: pointer.origin.x, y: pointer.origin.y)
            .allowsHitTesting(false)
            .transition(.identity)
        }
    }
}
