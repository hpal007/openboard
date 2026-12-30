import AppKit
import OpenBoardCore
import XCTest
@testable import OpenBoard

final class FoldedLaneTests: XCTestCase {
    @MainActor func testFoldingIsRememberedAndHidesWhatWasOpen() async throws {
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

    @MainActor func testOnlyLanesTheBoardShowsCanFold() throws {
        let board = try Board()
        defer { board.close() }
        let model = board.model
        let backlog = try XCTUnwrap(model.backlogLane)
        XCTAssertEqual(model.foldableLanes.map(\.id), model.lanes.map(\.id))
        board.defaults.set(false, forKey: SettingKey.showBacklogColumn)
        XCTAssertFalse(model.foldableLanes.contains { $0.id == backlog.id }, "no Backlog column")
        board.defaults.set(true, forKey: SettingKey.showBacklogColumn)
        board.defaults.set(WorkLayout.list.rawValue, forKey: SettingKey.workLayout)
        XCTAssertEqual(model.foldableLanes, [], "List view")
        XCTAssertFalse(PaletteCommand.available(in: model).contains { $0.id.hasPrefix("fold-") })
        board.defaults.set(WorkLayout.kanban.rawValue, forKey: SettingKey.workLayout)
        model.projectTab = .overview
        XCTAssertEqual(model.foldableLanes, [], "another tab")
    }

    @MainActor func testUnfoldAllIsInThePaletteWhileALaneIsFolded() throws {
        let board = try Board()
        defer { board.close() }
        let model = board.model
        XCTAssertFalse(PaletteCommand.available(in: model).contains { $0.id == "unfold-all" })
        model.setFolded(true, lanes: [board.todo, board.done])
        let unfold = try XCTUnwrap(PaletteCommand.available(in: model).first { $0.id == "unfold-all" })
        XCTAssertEqual(unfold.title, "Unfold All Lanes")
        unfold.run(model)
        XCTAssertFalse(model.lanes.contains(where: model.isFolded))
    }

    @MainActor func testOpeningAnItemShowsItsFoldedLane() throws {
        let board = try Board()
        defer { board.close() }
        let model = board.model
        model.setFolded(true, lanes: [board.todo])
        model.destination = .home
        model.open(board.task)
        XCTAssertEqual(model.selectedTaskID, board.task.id)
        XCTAssertFalse(model.isFolded(board.todo))
    }

    @MainActor func testHalfTypedTaskWaitsWhileItsLaneIsFolded() throws {
        let board = try Board()
        defer { board.close() }
        let model = board.model
        model.addingTaskInLaneID = board.todo.id
        model.setNewTaskTitle("Call the", in: board.todo)
        model.setFolded(true, lanes: [board.todo])
        XCTAssertNil(model.addingTaskInLaneID)
        // Another lane's field opens and closes empty, which clears only its own title.
        model.addingTaskInLaneID = board.done.id
        model.setNewTaskTitle("", in: board.done)
        model.addingTaskInLaneID = nil
        model.setFolded(false, lanes: [board.todo])
        XCTAssertEqual(model.addingTaskInLaneID, board.todo.id)
        XCTAssertEqual(model.newTaskTitle(in: board.todo), "Call the")
        model.destination = .home
        XCTAssertEqual(model.newTaskTitle(in: board.todo), "", "another page starts fresh")
    }

    @MainActor func testUnfoldingLeavesAnOpenFieldAlone() throws {
        let board = try Board()
        defer { board.close() }
        let model = board.model
        func foldWhileTyping() {
            model.addingTaskInLaneID = board.todo.id
            model.setFolded(true, lanes: [board.todo])
        }
        // To Do is folded while "Call the" is typed in it; Done keeps a title from a field left for another.
        model.setNewTaskTitle("Call the", in: board.todo)
        foldWhileTyping()
        model.setNewTaskTitle("Pay the", in: board.done)
        // A field is open in Done: unfolding To Do doesn't take it away.
        model.addingTaskInLaneID = board.done.id
        model.setFolded(false, lanes: [board.todo])
        XCTAssertEqual(model.addingTaskInLaneID, board.done.id)
        XCTAssertEqual(model.newTaskTitle(in: board.todo), "Call the", "its title still waits for its + button")
        // With no field open, Unfold All opens the lane that was folded while typing, not one that never was.
        foldWhileTyping()
        model.addingTaskInLaneID = nil
        model.setFolded(false, lanes: [board.done, board.todo])
        XCTAssertEqual(model.addingTaskInLaneID, board.todo.id)
        // A lane folded with its field closed stays closed when unfolded, title or not.
        model.addingTaskInLaneID = nil
        model.setFolded(true, lanes: [board.todo])
        model.setFolded(false, lanes: [board.todo])
        XCTAssertNil(model.addingTaskInLaneID)
        // Swimlanes have no new-task field, so none opens unseen to take the keyboard later.
        foldWhileTyping()
        board.defaults.set(SwimlaneGroup.priority.rawValue, forKey: SettingKey.swimlanes)
        model.setFolded(false, lanes: [board.todo])
        XCTAssertNil(model.addingTaskInLaneID)
        board.defaults.set(SwimlaneGroup.none.rawValue, forKey: SettingKey.swimlanes)
        // Opening an item in a folded lane shows it, without opening the lane's field.
        foldWhileTyping()
        model.open(board.task)
        XCTAssertFalse(model.isFolded(board.todo))
        XCTAssertEqual(model.selectedTaskID, board.task.id)
        XCTAssertNil(model.addingTaskInLaneID)
        XCTAssertEqual(model.newTaskTitle(in: board.todo), "Call the", "its title still waits")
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
