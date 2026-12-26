import AppKit
import OpenBoardCore
import XCTest
@testable import OpenBoard

final class FoldedLaneTests: XCTestCase {
    @MainActor func testFoldingIsRememberedAndHidesWhatWasOpen() throws {
        let board = try Board()
        defer { board.close() }
        let model = board.model
        model.selectedTaskID = board.task.id
        model.addingTaskInLaneID = board.todo.id
        model.setFolded(true, lanes: [board.done])
        XCTAssertEqual(model.selectedTaskID, board.task.id, "another lane's item stays open")
        model.setFolded(true, lanes: [board.todo])
        XCTAssertNil(model.selectedTaskID)
        XCTAssertNil(model.addingTaskInLaneID)
        let saved = FoldedLanes(rawValue: try XCTUnwrap(board.defaults.string(forKey: SettingKey.foldedLanes)))
        XCTAssertEqual(saved.ids, [board.todo.id, board.done.id])
        model.setFolded(false, lanes: model.lanes)
        XCTAssertEqual(board.defaults.string(forKey: SettingKey.foldedLanes), "")
    }

    @MainActor func testDropOnFoldedLaneLandsOnTop() async throws {
        try await checkDrop(row: nil)
    }

    @MainActor func testDropOnFoldedSwimlaneCellLandsOnTop() async throws {
        try await checkDrop(row: "module:none")
    }

    @MainActor private func checkDrop(row: String?) async throws {
        let board = try Board()
        defer { board.close() }
        let drag = board.model.boardDrag
        let earlier = try board.store.createTask(laneId: board.done.id, title: "Earlier", atTop: false)
        board.model.reload()
        let target = DropTarget(laneID: board.done.id, slot: 0, swimlaneKey: row)
        let key = target.targetKey
        let strip = CGRect(x: 270, y: 20, width: 40, height: 500)
        drag.geometry.measureCard(board.task.id, owner: UUID(), frame: CGRect(x: 10, y: 20, width: 240, height: 80))
        if let row { drag.geometry.cellMeta[key] = (board.done.id, row) }
        drag.geometry.viewports[key] = strip
        drag.geometry.lanes[key] = strip
        drag.geometry.orders[key, default: BoardDropLayout()].update([earlier.id])
        drag.geometry.folded.insert(key)
        // Low on the strip: no card is measured there, and none is needed.
        drag.update(board.task, location: CGPoint(x: 290, y: 480), start: CGPoint(x: 30, y: 40), model: board.model)
        XCTAssertEqual(board.model.dragging?.target, target)
        drag.end(board.task, model: board.model)
        XCTAssertEqual(drag.pointer.landing?.x, strip.midX - 120)
        XCTAssertTrue(drag.pointer.isTuckedAway)
        try await Task.sleep(for: .milliseconds(250))
        let lane = try board.store.tasks(projectId: board.project.id).filter { $0.laneId == board.done.id }
        XCTAssertEqual(lane.sorted { $0.sortOrder < $1.sortOrder }.map(\.id), [board.task.id, earlier.id])
        drag.detach(model: board.model)
        XCTAssertFalse(drag.pointer.isTuckedAway)
    }

    @MainActor private struct Board {
        let store: ProjectStore
        let project: Project
        let todo: Lane
        let done: Lane
        let task: TaskItem
        let suite = "OpenBoard-folding-\(UUID().uuidString)"
        let defaults: UserDefaults
        let model: AppModel

        init() throws {
            _ = NSApplication.shared
            store = try ProjectStore.open(path: ":memory:")
            project = try store.createProject(name: "Folding")
            let lanes = try store.lanes(projectId: project.id)
            todo = try XCTUnwrap(lanes.first { $0.status == .todo })
            done = try XCTUnwrap(lanes.first { $0.status == .done })
            task = try store.createTask(laneId: todo.id, title: "Fold me", atTop: false)
            defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
            model = AppModel(store: store, storePath: ":memory:", defaults: defaults)
            model.destination = .project(project.id)
        }

        func close() { defaults.removePersistentDomain(forName: suite) }
    }
}
