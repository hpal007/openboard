import OpenBoardCore
import XCTest
@testable import OpenBoard

final class ItemLinksTests: XCTestCase {
    @MainActor private func makeModel() throws -> (AppModel, ProjectStore, Project, () -> Void) {
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "Links Test")
        let suite = "OpenBoard-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        let model = AppModel(store: store, storePath: ":memory:", defaults: defaults)
        model.destination = .project(project.id)
        return (model, store, project, { defaults.removePersistentDomain(forName: suite) })
    }

    @MainActor func testCreateDeleteBlockedAndCrossProjectLookup() async throws {
        let (model, store, project, cleanup) = try makeModel()
        defer { cleanup() }

        let lanes = model.lanes(forProject: project.id)
        let todo = try XCTUnwrap(lanes.first { $0.status == .todo })
        let blocker = try store.createTask(laneId: todo.id, title: "Blocker", atTop: false)

        let secondProject = try store.createProject(name: "Other")
        let secondTodo = try XCTUnwrap(store.lanes(projectId: secondProject.id).first { $0.status == .todo })
        let blocked = try store.createTask(laneId: secondTodo.id, title: "Blocked", atTop: false)
        model.reload()

        XCTAssertTrue(model.createItemLink(sourceItemID: blocker.id, kind: .blocks, targetItemID: blocked.id, targetRef: nil))
        XCTAssertTrue(model.createItemLink(sourceItemID: blocker.id, kind: .evidence, targetItemID: nil, targetRef: "https://example.com"))
        XCTAssertFalse(model.isBlocked(blocker.id))
        XCTAssertEqual(model.links(for: blocker.id).count, 2)
        XCTAssertEqual(model.findTask(byID: blocked.id)?.id, blocked.id)

        // Switching to the second project shows the blocked state from the cross-project blocker
        // and keeps single-lookup task(id:) working for active, archived, and missing tasks.
        model.destination = .project(secondProject.id)
        XCTAssertTrue(model.isBlocked(blocked.id))
        XCTAssertEqual(model.findTask(byID: blocker.id)?.id, blocker.id)
        XCTAssertNil(model.findTask(byID: "nonexistent"))

        _ = try store.archiveTask(id: blocker.id)
        XCTAssertEqual(model.findTask(byID: blocker.id)?.id, blocker.id)
        _ = try store.restoreTask(id: blocker.id)

        let linkID = try XCTUnwrap(model.links(for: blocked.id).first?.id)
        model.deleteItemLink(id: linkID)
        XCTAssertFalse(model.isBlocked(blocked.id))
        XCTAssertTrue(model.links(for: blocked.id).isEmpty)
    }

    @MainActor func testOpenLinkCandidatesExcludesDoneArchivedAndSelfAndFilters() async throws {
        let (model, store, project, cleanup) = try makeModel()
        defer { cleanup() }

        let lanes = model.lanes(forProject: project.id)
        let todo = try XCTUnwrap(lanes.first { $0.status == .todo })
        let done = try XCTUnwrap(lanes.first { $0.status == .done })
        let source = try store.createTask(laneId: todo.id, title: "Source work item", atTop: false)
        let openTarget = try store.createTask(laneId: todo.id, title: "Fix HTTPS redirect", atTop: false)
        _ = try store.createTask(laneId: done.id, title: "Already done", atTop: false)
        let archivedTarget = try store.createTask(laneId: todo.id, title: "Archived item", atTop: false)
        _ = try store.archiveTask(id: archivedTarget.id)
        model.reloadTasks()

        let candidates = model.openLinkCandidates(excluding: source.id)
        XCTAssertEqual(candidates.map(\.id), [openTarget.id])
        XCTAssertTrue(candidates[0].matches(["https"]))
        XCTAssertTrue(candidates[0].matches(["redirect", "links"]))
        XCTAssertFalse(candidates[0].matches(["missing"]))
    }

    @MainActor func testBoardMoveToDoneClearsBlockedStatus() async throws {
        let (model, store, project, cleanup) = try makeModel()
        defer { cleanup() }

        let lanes = model.lanes(forProject: project.id)
        let todo = try XCTUnwrap(lanes.first { $0.status == .todo })
        let done = try XCTUnwrap(lanes.first { $0.status == .done })
        let blocker = try store.createTask(laneId: todo.id, title: "Blocker", atTop: false)
        let downstream = try store.createTask(laneId: todo.id, title: "Downstream", atTop: false)
        model.reloadTasks()

        XCTAssertTrue(model.createItemLink(sourceItemID: blocker.id, kind: .blocks, targetItemID: downstream.id, targetRef: nil))
        XCTAssertTrue(model.isBlocked(downstream.id))

        let revision = model.taskRevision
        let result = try await BoardMoveWriter(store: store).move(blocker.id, to: done.id, at: 0).get()
        model.acceptBoardMove(result, ifUnchangedSince: revision)

        XCTAssertFalse(model.isBlocked(downstream.id))
    }

    @MainActor func testAddLinkSheetHonorsSingleModalRule() async throws {
        let (model, store, project, cleanup) = try makeModel()
        defer { cleanup() }

        let todo = try XCTUnwrap(model.lanes(forProject: project.id).first { $0.status == .todo })
        let task = try store.createTask(laneId: todo.id, title: "Task", atTop: false)
        model.reloadTasks()

        model.taskAddingLink = task
        XCTAssertEqual(model.taskAddingLink?.id, task.id)

        model.beginNewTask()
        XCTAssertNil(model.taskAddingLink)
        XCTAssertNotNil(model.taskDraft)

        model.taskAddingLink = task
        XCTAssertNil(model.taskDraft)
        XCTAssertEqual(model.taskAddingLink?.id, task.id)
    }
}
