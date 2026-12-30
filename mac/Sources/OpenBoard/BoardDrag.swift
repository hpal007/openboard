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
    private(set) var cellCards: [String: [String: CGRect]] = [:]
    var cellMeta: [String: (laneID: String, swimlaneKey: String)] = [:]
    /// Folded lanes (or their swimlane cells). They show no cards, so a drop lands on top of the lane.
    var folded: Set<String> = []
    private var cardMeasurements: [String: [UUID: (generation: Int, frame: CGRect, laneID: String?)]] = [:]
    private var contentOrigins: [String: CGPoint] = [:]
    private var nextGeneration = 0

    func measureCard(_ id: String, owner: UUID, frame: CGRect, laneID: String? = nil) {
        #if TEST_TOOLS
        let measurementStart = DragProfile.startTiming()
        defer { DragProfile.finishTiming("card_geometry", since: measurementStart) }
        #endif
        let generation = cardMeasurements[id]?[owner]?.generation ?? nextGeneration
        if cardMeasurements[id]?[owner] == nil { nextGeneration += 1 }
        cardMeasurements[id, default: [:]][owner] = (generation, frame, laneID)
        resolveCard(id)
    }

    func removeCard(_ id: String, owner: UUID) {
        cardMeasurements[id]?[owner] = nil
        resolveCard(id)
        if cardMeasurements[id]?.isEmpty == true { cardMeasurements[id] = nil }
    }

    /// Cards report layout within stationary lane content. Scrolling changes this one translation,
    /// without asking every card's geometry observer to resolve its board-space frame again.
    func measureContentOrigin(_ origin: CGPoint, laneID: String) {
        guard contentOrigins[laneID] != origin else { return }
        contentOrigins[laneID] = origin
        for (id, measurements) in cardMeasurements where measurements.values.contains(where: { $0.laneID == laneID }) {
            resolveCard(id)
        }
    }

    func removeContentOrigin(laneID: String) {
        contentOrigins[laneID] = nil
    }

    private func resolveCard(_ id: String) {
        guard let measurements = cardMeasurements[id], !measurements.isEmpty else {
            cards[id] = nil
            for key in cellCards.keys { cellCards[key]?[id] = nil }
            return
        }
        if let latest = measurements.values.max(by: { $0.generation < $1.generation }) {
            let origin = latest.laneID.flatMap { contentOrigins[$0] } ?? .zero
            cards[id] = latest.frame.offsetBy(dx: origin.x, dy: origin.y)
        }
        var activeKeys: Set<String> = []
        for measurement in measurements.values {
            guard let targetKey = measurement.laneID else { continue }
            activeKeys.insert(targetKey)
            let origin = contentOrigins[targetKey] ?? .zero
            cellCards[targetKey, default: [:]][id] = measurement.frame.offsetBy(dx: origin.x, dy: origin.y)
        }
        for key in cellCards.keys where !activeKeys.contains(key) {
            cellCards[key]?[id] = nil
        }
    }

    private(set) var placeholders: [String: BoardPlaceholder] = [:]
    private var placeholderOwners: [UUID: (laneID: String, slot: Int, generation: Int)] = [:]
    private var placeholderMeasurements: [String: [UUID: (generation: Int, value: BoardPlaceholder)]] = [:]

    /// Only appearance creates a lease. A late geometry callback cannot revive a removed view.
    func registerPlaceholder(laneID: String, slot: Int, owner: UUID) {
        guard placeholderOwners[owner] == nil else { return }
        placeholderOwners[owner] = (laneID, slot, nextGeneration)
        nextGeneration += 1
    }

    @discardableResult
    func measurePlaceholder(_ frame: CGRect, laneID: String, slot: Int, owner: UUID) -> Bool {
        guard let lease = placeholderOwners[owner], lease.laneID == laneID, lease.slot == slot,
              frame.origin.x.isFinite, frame.origin.y.isFinite,
              frame.width.isFinite, frame.height.isFinite, frame.width > 0, frame.height >= 44 else { return false }
        placeholderMeasurements[laneID, default: [:]][owner] =
            (lease.generation, BoardPlaceholder(slot: slot, frame: frame))
        resolvePlaceholder(laneID)
        return true
    }

    func removePlaceholder(laneID: String, owner: UUID) {
        placeholderOwners[owner] = nil
        placeholderMeasurements[laneID]?[owner] = nil
        resolvePlaceholder(laneID)
    }

    func clearPlaceholders(laneID: String? = nil) {
        if let laneID {
            placeholderOwners = placeholderOwners.filter { $0.value.laneID != laneID }
            placeholderMeasurements[laneID] = nil
            placeholders[laneID] = nil
        } else {
            placeholderOwners.removeAll()
            placeholderMeasurements.removeAll()
            placeholders.removeAll()
        }
    }

    private func resolvePlaceholder(_ laneID: String) {
        placeholders[laneID] = placeholderMeasurements[laneID]?.values.max { $0.generation < $1.generation }?.value
        if placeholderMeasurements[laneID]?.isEmpty == true { placeholderMeasurements[laneID] = nil }
    }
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
    /// The card shrinks away into a folded lane.
    var isTuckedAway = false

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
    var testCommittedDrops = 0
    var testLandingOrigin: CGPoint?
    #endif
    var viewportWidth: CGFloat = 0
    var scrollBy: ((CGFloat) -> Bool)?
    var scrollLaneBy: [String: (CGFloat) -> Bool] = [:]
    var scrollSwimlanesBy: ((CGFloat) -> Bool)?
    var swimlanesViewport: CGRect?
    private var displayLink: CADisplayLink?
    private weak var model: AppModel?
    private var session = UUID()
    private var lastFrameTime: CFTimeInterval?
    private var origin: CGPoint = .zero
    private var sourceTargetKey: String?
    private var retargetScheduled = false
    private var pendingDrop: TaskItem?
    private var dropRecovery: Task<Void, Never>?
    private var pendingCompletion: BoardDropCompletion?
    /// The project changed under a drag: the rest of that gesture does nothing.
    private var ignoresGesture = false

    /// A plain curve, not a spring: it ends exactly on time, so the real card takes over without a wait.
    private static let landingMotion = Animation.timingCurve(0.2, 0.9, 0.25, 1, duration: 0.17)
    private static let edgeZone: CGFloat = 64
    private static let maxScrollSpeed: CGFloat = 900

    var isActive: Bool {
        pointer.task != nil
    }

    /// Resolve the initial card once; subsequent events retain it even when its lazy row disappears.
    func update(location: CGPoint, start: CGPoint, model: AppModel) {
        guard !ignoresGesture else { return }
        if let task = pointer.task {
            update(task, location: location, start: start, model: model)
            return
        }
        if !geometry.cellMeta.isEmpty {
            if let swimlanesViewport, !swimlanesViewport.contains(start) { return }
            for (targetKey, meta) in geometry.cellMeta {
                guard geometry.viewports[targetKey]?.contains(start) == true,
                      let frames = geometry.cellCards[targetKey],
                      let hit = frames.first(where: { $0.value.contains(start) }),
                      let task = model.tasks.first(where: { $0.id == hit.key })
                else { continue }
                update(task, location: location, start: start,
                       sourceTargetKey: targetKey, sourceSwimlaneKey: meta.swimlaneKey, model: model)
                return
            }
            return
        }
        guard let task = model.tasks.first(where: {
            geometry.cards[$0.id]?.contains(start) == true
                && geometry.viewports[$0.laneId]?.contains(start) == true
        }) else { return }
        update(task, location: location, start: start, model: model)
    }

    func update(_ task: TaskItem, location: CGPoint, start: CGPoint,
                sourceTargetKey: String? = nil, sourceSwimlaneKey: String? = nil, model: AppModel) {
        if pointer.task == nil {
            guard pointer.landing == nil else { return }
            begin(task, at: start, sourceTargetKey: sourceTargetKey, sourceSwimlaneKey: sourceSwimlaneKey, model: model)
        }
        guard pointer.task?.id == task.id, pointer.landing == nil, model.dragging?.isLanding != true else { return }
        pointer.location = location
        retarget(model: model)
        updateAutoScroll(model: model)
    }

    func end(_ task: TaskItem, model: AppModel, allowEstimate: Bool = false) {
        #if TEST_TOOLS
        testEndCalls += 1
        #endif
        guard pointer.task?.id == task.id, pointer.landing == nil, let dragging = model.dragging else { return }
        stopAutoScroll()
        if let target = dragging.target, let lane = model.lanes.first(where: { $0.id == target.laneID }) {
            let targetKey = target.targetKey
            model.dragging?.isLanding = true
            let measured = geometry.placeholders[targetKey].flatMap { $0.slot == target.slot ? $0.frame.origin : nil }
            let isFolded = geometry.folded.contains(targetKey)
            let landing = isFolded ? foldedOrigin(targetKey)
                : measured ?? (allowEstimate ? estimatedOrigin(target, taskID: task.id, model: model) : nil)
            guard let landing else {
                if allowEstimate {
                    returnHome(task.id, model: model)
                } else if pendingDrop == nil {
                    pendingDrop = task
                    let token = session
                    // Geometry normally resumes this immediately. Bound the exceptional missing-
                    // callback path, including hidden lanes, without polling the normal drag loop.
                    dropRecovery = Task { [weak self, weak model] in
                        do { try await Task.sleep(for: .milliseconds(50)) } catch { return }
                        guard let self, let model, self.session == token, self.pendingDrop != nil else { return }
                        self.end(task, model: model, allowEstimate: true)
                    }
                }
                return
            }
            cancelDropRecovery()
            let others = otherCards(inTargetKey: targetKey, lane: lane,
                                    excluding: (target.swimlaneKey == nil || dragging.sourceTargetKey == targetKey) ? task.id : nil,
                                    model: model)
            let all = model.tasks(in: lane).filter { $0.id != task.id }
            let index: Int
            if target.slot < others.count {
                let anchor = others[target.slot...].first { $0.id != task.id }
                index = anchor.flatMap { item in all.firstIndex { $0.id == item.id } } ?? all.count
            } else if let last = others.last(where: { $0.id != task.id }),
                      let lastIndex = all.firstIndex(where: { $0.id == last.id }) {
                index = lastIndex + 1
            } else {
                index = all.count
            }
            let swimlaneChange = Self.swimlaneChange(from: dragging.sourceSwimlaneKey, to: target.swimlaneKey)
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
            #if TEST_TOOLS
            testLandingOrigin = landing
            #endif
            glide(to: landing, tuckedAway: isFolded) {
                completion.animationFinished = true
                completion.finishIfReady()
            }
            Task {
                let result = await model.boardMoveWriter.move(task.id, to: lane.id, at: index, swimlaneChange: swimlaneChange)
                // Reflow as soon as the commit succeeds, concurrently with the remaining glide.
                // Only the visual handoff waits for both events; no second delayed lane animation.
                if case .success(let saved) = result {
                    #if TEST_TOOLS
                    testCommittedDrops += 1
                    #endif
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
        cancelDropRecovery()
        let token = session
        withAnimation(Board.motion) {
            model.dragging?.target = nil
            model.dragging?.isLanding = true
        }
        let home = sourceTargetKey.flatMap { geometry.cellCards[$0]?[taskID]?.origin } ?? geometry.cards[taskID]?.origin ?? origin
        glide(to: home) { [self] in
            guard session == token else { return }
            finishLanding(taskID, model: model)
        }
    }

    /// Another project opens: its lanes can't take the card, so let go of it where it came from.
    func leaveProject(model: AppModel) {
        guard pointer.task != nil else { return }
        // A card that's landing was already let go: the next gesture is a new drag.
        guard pointer.landing == nil, model.dragging?.isLanding != true else { return }
        ignoresGesture = true
        session = UUID()
        model.endDrag()
        reset()
    }

    /// The mouse came up, whether or not a card was still held.
    func gestureEnded() { ignoresGesture = false }

    /// The gesture was cut short (the window lost focus, the card went away): put the card back.
    func abandon(_ task: TaskItem, model: AppModel) {
        guard pointer.task?.id == task.id, pointer.landing == nil, model.dragging?.isLanding != true else { return }
        model.dragging?.target = nil
        end(task, model: model)
    }

    private func begin(_ task: TaskItem, at start: CGPoint, sourceTargetKey: String? = nil,
                       sourceSwimlaneKey: String? = nil, model: AppModel) {
        guard let frame = sourceTargetKey.flatMap({ geometry.cellCards[$0]?[task.id] }) ?? geometry.cards[task.id] else { return }
        session = UUID()
        origin = frame.origin
        self.sourceTargetKey = sourceTargetKey
        geometry.clearPlaceholders()
        pointer.task = task
        pointer.size = frame.size
        pointer.grabOffset = CGSize(width: start.x - frame.minX, height: start.y - frame.minY)
        pointer.isLifted = false
        model.selectedTaskID = nil
        withAnimation(Board.motion) {
            model.dragging = DraggedTask(
                taskID: task.id,
                height: frame.height,
                sourceTargetKey: sourceTargetKey,
                sourceSwimlaneKey: sourceSwimlaneKey
            )
        }
        Task { [pointer] in
            withAnimation(.smooth(duration: 0.16)) { pointer.isLifted = true }
        }
        NSCursor.closedHand.push()
        self.model = model
    }

    private func retarget(model: AppModel) {
        guard let dragging = model.dragging else { return }
        #if TEST_TOOLS
        let targetStart = DragProfile.startTiming()
        #endif
        let target = target(at: pointer.location, dragging: dragging, model: model)
        #if TEST_TOOLS
        DragProfile.finishTiming("target_calculation", since: targetStart)
        #endif
        if target != dragging.target {
            #if TEST_TOOLS
            let publishStart = DragProfile.startTiming()
            defer { DragProfile.finishTiming("target_publication", since: publishStart) }
            #endif
            withAnimation(Board.motion) { model.dragging?.target = target }
        }
    }

    private func target(at location: CGPoint, dragging: DraggedTask, model: AppModel) -> DropTarget? {
        let reach = Board.laneSpacing / 2 + 1
        if !geometry.cellMeta.isEmpty {
            if let swimlanesViewport, !swimlanesViewport.insetBy(dx: -reach, dy: 0).contains(location) {
                return nil
            }
            guard let hit = geometry.cellMeta.first(where: { key, _ in
                guard let rawViewport = geometry.viewports[key] else { return false }
                let clipped = swimlanesViewport.map { rawViewport.intersection($0) } ?? rawViewport
                return !clipped.isNull && clipped.insetBy(dx: -reach, dy: -4).contains(location)
            }) else { return nil }
            if geometry.folded.contains(hit.key) {
                return DropTarget(laneID: hit.value.laneID, slot: 0, swimlaneKey: hit.value.swimlaneKey)
            }
            guard let rawViewport = geometry.viewports[hit.key], let order = geometry.orders[hit.key]
            else { return nil }
            let viewport = swimlanesViewport.map { rawViewport.intersection($0) } ?? rawViewport
            let key = hit.key
            let meta = hit.value
            if let current = dragging.target, current.targetKey == key,
               let placeholder = geometry.placeholders[key], placeholder.slot == current.slot,
               placeholder.frame.contains(location) { return current }
            guard let slot = order.slot(at: location.y,
                                        excluding: dragging.sourceTargetKey == key ? dragging.taskID : nil,
                                        frames: geometry.cellCards[key] ?? [:], viewport: viewport) else { return nil }
            return DropTarget(laneID: meta.laneID, slot: slot, swimlaneKey: meta.swimlaneKey)
        }
        guard let lane = model.lanes.first(where: {
            geometry.lanes[$0.id]?.insetBy(dx: -reach, dy: 0).contains(location) ?? false
        }) else { return nil }
        if geometry.folded.contains(lane.id) { return DropTarget(laneID: lane.id, slot: 0) }
        guard let viewport = geometry.viewports[lane.id], let order = geometry.orders[lane.id]
        else { return nil }
        if let current = dragging.target, current.laneID == lane.id, current.swimlaneKey == nil,
           let placeholder = geometry.placeholders[lane.id], placeholder.slot == current.slot,
           placeholder.frame.contains(location) { return current }
        guard let slot = order.slot(at: location.y, excluding: dragging.taskID,
                                    frames: geometry.cards, viewport: viewport) else { return nil }
        return DropTarget(laneID: lane.id, slot: slot)
    }

    private func glide(to point: CGPoint, tuckedAway: Bool = false, then finish: @escaping () -> Void) {
        withAnimation(Self.landingMotion, completionCriteria: .removed) {
            pointer.landing = point
            pointer.isTuckedAway = tuckedAway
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
        cancelDropRecovery()
        sourceTargetKey = nil
        pointer.task = nil
        pointer.landing = nil
        pointer.isLifted = false
        pointer.isTuckedAway = false
        NSCursor.pop()
    }

    func measuredPlaceholder(_ frame: CGRect, laneID: String, slot: Int, owner: UUID, model: AppModel) {
        guard geometry.measurePlaceholder(frame, laneID: laneID, slot: slot, owner: owner) else { return }
        if let task = pendingDrop, model.dragging?.target?.targetKey == laneID,
           model.dragging?.target?.slot == slot {
            end(task, model: model)
        }
    }

    private func cancelDropRecovery() {
        dropRecovery?.cancel()
        dropRecovery = nil
        pendingDrop = nil
    }

    func removedPlaceholder(laneID: String, owner: UUID, model: AppModel) {
        geometry.removePlaceholder(laneID: laneID, owner: owner)
        if let task = pendingDrop { end(task, model: model) }
    }

    func removedLane(_ laneID: String, model: AppModel) {
        geometry.orders[laneID] = nil
        geometry.viewports[laneID] = nil
        geometry.clearPlaceholders(laneID: laneID)
        geometry.lanes[laneID] = nil
        geometry.folded.remove(laneID)
        if let task = pendingDrop, model.dragging?.target?.targetKey == laneID {
            returnHome(task.id, model: model)
        }
    }

    /// Centers the lifted card on a folded lane, at the height it was let go.
    private func foldedOrigin(_ targetKey: String) -> CGPoint? {
        guard let lane = geometry.lanes[targetKey] else { return nil }
        return CGPoint(x: lane.midX - pointer.size.width / 2, y: pointer.origin.y)
    }

    /// Approximate only the animation; the database index still comes from the selected slot.
    private func estimatedOrigin(_ target: DropTarget, taskID: String, model: AppModel) -> CGPoint? {
        guard let viewport = geometry.viewports[target.targetKey], geometry.lanes[target.targetKey] != nil,
              let order = geometry.orders[target.targetKey] else { return nil }
        let frames = target.swimlaneKey == nil ? geometry.cards : (geometry.cellCards[target.targetKey] ?? [:])
        let ids = order.ids.filter { $0 != taskID }
        guard target.slot >= 0, target.slot <= ids.count else { return nil }
        if target.slot < ids.count, let next = frames[ids[target.slot]] { return next.origin }
        if target.slot > 0, let previous = frames[ids[target.slot - 1]] {
            let density = model.defaults.choice(SettingKey.density, default: CardDensity.comfortable)
            return CGPoint(x: previous.minX, y: previous.maxY + density.spacing)
        }
        // With no neighbouring measurement there is no reliable destination: cancel gracefully.
        guard ids.isEmpty, viewport.width > 16, viewport.height > 0 else { return nil }
        return CGPoint(x: viewport.minX + 8, y: viewport.minY)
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
        // A board that goes away may never hear the mouse come up.
        ignoresGesture = false
        // A disappearing view may never deliver its animation completion. The write still owns
        // publication, but it must not clear a subsequent drag or leave the cursor pushed.
        pendingCompletion?.animationFinished = true
        pendingCompletion?.finishIfReady()
        pendingCompletion = nil
        scrollBy = nil
        scrollSwimlanesBy = nil
        swimlanesViewport = nil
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
        if swimlanesViewport != nil, velocity.dy != 0 {
            moved = (scrollSwimlanesBy?(velocity.dy * dt) ?? false) || moved
        } else if let laneID = laneUnderPointer(), velocity.dy != 0 {
            moved = (scrollLaneBy[laneID]?(velocity.dy * dt) ?? false) || moved
        }
        if !moved { stopAutoScroll() }
        // Scroll geometry callbacks do the hit test after the layout has moved.
    }

    private func laneUnderPointer() -> String? {
        geometry.viewports.first {
            !geometry.folded.contains($0.key)
                && $0.value.minX <= pointer.location.x && pointer.location.x <= $0.value.maxX
        }?.key
    }

    private func scrollVelocity() -> CGVector {
        let x = Self.edgeSpeed(pointer.location.x, lower: 0, upper: viewportWidth)
        let y: CGFloat
        if let swimlanesViewport {
            y = Self.edgeSpeed(pointer.location.y, lower: swimlanesViewport.minY, upper: swimlanesViewport.maxY)
        } else {
            y = laneUnderPointer().flatMap { geometry.viewports[$0] }.map {
                Self.edgeSpeed(pointer.location.y, lower: $0.minY, upper: $0.maxY)
            } ?? 0
        }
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

    private func otherCards(inTargetKey targetKey: String, lane: Lane, excluding taskID: String?, model: AppModel) -> [TaskItem] {
        let ids = geometry.orders[targetKey]?.ids ?? []
        let byID = Dictionary(uniqueKeysWithValues: model.tasks(in: lane).map { ($0.id, $0) })
        return ids.compactMap { $0 == taskID ? nil : byID[$0] }
    }

    static func swimlaneChange(from sourceKey: String?, to targetKey: String?) -> BoardSwimlaneChange? {
        guard let targetKey, sourceKey != targetKey else { return nil }
        if targetKey == "module:none" { return .module(nil) }
        if targetKey.hasPrefix("module:") {
            return .module(String(targetKey.dropFirst("module:".count)))
        }
        if targetKey.hasPrefix("priority:") {
            let suffix = String(targetKey.dropFirst("priority:".count))
            switch suffix {
            case "urgent": return .priority(.urgent)
            case "high": return .priority(.high)
            case "medium": return .priority(.medium)
            case "low": return .priority(.low)
            case "noPriority": return .priority(.noPriority)
            default: return nil
            }
        }
        if targetKey == "label:none" {
            let fromID = sourceKey?.hasPrefix("label:") == true && sourceKey != "label:none"
                ? String(sourceKey!.dropFirst("label:".count)) : nil
            return .label(from: fromID, to: nil)
        }
        if targetKey.hasPrefix("label:") {
            let fromID = sourceKey?.hasPrefix("label:") == true && sourceKey != "label:none"
                ? String(sourceKey!.dropFirst("label:".count)) : nil
            return .label(from: fromID, to: String(targetKey.dropFirst("label:".count)))
        }
        return nil
    }

}

/// The card that follows the mouse, lifted a little, and settles flat as it lands.
struct LiftedCard: View {
    let model: AppModel
    let pointer: DragPointer

    var body: some View {
        if let task = pointer.task {
            // The pointer and the slots are measured from the board's left edge in every language.
            PhysicalCoordinates { direction in
                LiftedCardContent(model: model, task: task)
                    .environment(\.layoutDirection, direction)
                    .frame(width: pointer.size.width)
                    .shadow(color: .black.opacity(pointer.isLifted ? 0.2 : 0), radius: pointer.isLifted ? 16 : 0,
                            y: pointer.isLifted ? 10 : 0)
                    .scaleEffect(pointer.isTuckedAway ? 0.1 : pointer.isLifted ? 1.03 : 1)
                    .opacity(pointer.isTuckedAway ? 0 : 1)
                    .rotationEffect(.degrees(pointer.isLifted ? 1.2 : 0))
                    .offset(x: pointer.origin.x, y: pointer.origin.y)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
            .allowsHitTesting(false)
            .transition(.identity)
        }
    }
}

/// Pointer motion transforms this content without rebuilding its chips and title.
private struct LiftedCardContent: View {
    let model: AppModel
    let task: TaskItem

    var body: some View {
        TaskCard(task: task, identifier: model.identifier(of: task),
                 labels: model.labels(of: task), module: model.module(of: task),
                 isSelected: false, isBlocked: model.isBlocked(task.id))
    }
}
