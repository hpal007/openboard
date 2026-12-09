import XCTest
import SQLite3
import OpenBoardCore
@testable import OpenBoard

final class BoardMoveWriterTests: XCTestCase {
    @MainActor func testContendedWriteLeavesMainActorResponsiveAndCanBeRetried() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let path = directory.appendingPathComponent("store.sqlite").path
        let store = try ProjectStore.open(path: path)
        let project = try store.createProject(name: "Regression")
        let lanes = try store.lanes(projectId: project.id)
        let source = try XCTUnwrap(lanes.first { $0.status == .todo })
        let target = try XCTUnwrap(lanes.first { $0.status == .doing })
        let task = try store.createTask(laneId: source.id, title: "Move", atTop: false)
        var lock: OpaquePointer?
        XCTAssertEqual(sqlite3_open(path, &lock), SQLITE_OK)
        defer { sqlite3_close(lock) }
        XCTAssertEqual(sqlite3_exec(lock, "BEGIN IMMEDIATE", nil, nil, nil), SQLITE_OK)
        let writer = BoardMoveWriter(store: store)
        let start = ContinuousClock.now
        let write = Task { await writer.move(task.id, to: target.id, at: 0) }
        // This continuation must run while SQLite is waiting, rather than after its 5 s timeout.
        try await Task.sleep(for: .milliseconds(150))
        let elapsed = start.duration(to: .now)
        XCTAssertLessThan(elapsed, .seconds(2))
        XCTAssertEqual(sqlite3_exec(lock, "COMMIT", nil, nil, nil), SQLITE_OK)
        let firstResult = await write.value
        if case .failure = firstResult {
            // WAL read-to-write upgrades can reject immediately, rather than wait for busy_timeout.
            XCTAssertEqual(try store.tasks(projectId: project.id).first?.laneId, source.id)
        }
        let saved = try await writer.move(task.id, to: target.id, at: 0).get()
        XCTAssertEqual(saved.task.laneId, target.id)
        let reopened = try ProjectStore.open(path: path)
        XCTAssertEqual(try reopened.tasks(projectId: project.id).first?.laneId, target.id)
    }

    @MainActor func testRejectedMoveLeavesOriginalTaskAndOrderIntact() async throws {
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "Regression")
        let lane = try XCTUnwrap(store.lanes(projectId: project.id).first)
        let task = try store.createTask(laneId: lane.id, title: "Stay", atTop: false)
        let before = try store.tasks(projectId: project.id)
        let result = await BoardMoveWriter(store: store).move(task.id, to: "missing", at: 0)
        guard case .failure = result else { return XCTFail("Invalid lane must fail") }
        XCTAssertEqual(try store.tasks(projectId: project.id), before)
    }

    @MainActor func testPublishingMovePreservesOtherEdits() async throws {
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "Regression")
        let lanes = try store.lanes(projectId: project.id)
        let source = try XCTUnwrap(lanes.first { $0.status == .todo })
        let target = try XCTUnwrap(lanes.first { $0.status == .doing })
        let first = try store.createTask(laneId: target.id, title: "First", atTop: false)
        let task = try store.createTask(laneId: source.id, title: "Move", atTop: false)
        let suite = "OpenBoard-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = AppModel(store: store, storePath: ":memory:", defaults: defaults)
        model.destination = .project(project.id)
        let revision = model.taskRevision
        let moved = try store.moveTask(id: task.id, laneId: target.id, index: 1)
        var edited = task
        edited.title = "Edited while saving"
        model.save(edited)
        model.acceptBoardMove(BoardMoveResult(task: moved, destination: try store.tasks(projectId: project.id).filter { $0.laneId == target.id }),
                              ifUnchangedSince: revision)
        XCTAssertEqual(model.tasks(in: target).map(\.id), [first.id, task.id])
        XCTAssertEqual(model.tasks(in: target).last?.title, "Edited while saving")
        XCTAssertTrue(model.tasks(in: source).isEmpty)
    }
    @MainActor func testCompletionWaitsForBothEventsAndPublishesOnlyOnce() async {
        enum Failure: Error { case expected }
        for animationFirst in [false, true] {
            var publications = 0
            let completion = BoardDropCompletion { _ in publications += 1 }
            if animationFirst { completion.animationFinished = true }
            else { completion.result = .failure(Failure.expected) }
            completion.finishIfReady()
            XCTAssertEqual(publications, 0)
            completion.animationFinished = true
            completion.result = .failure(Failure.expected)
            completion.finishIfReady()
            completion.finishIfReady()
            XCTAssertEqual(publications, 1)
        }
    }

    @MainActor func testPublishedOrderMatchesStoreWithArchivedRows() async throws {
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "Archived ranks")
        let lanes = try store.lanes(projectId: project.id)
        let source = try XCTUnwrap(lanes.first { $0.status == .todo })
        let target = try XCTUnwrap(lanes.first { $0.status == .doing })
        let archived = try store.createTask(laneId: target.id, title: "Archived", atTop: false)
        _ = try store.createTask(laneId: target.id, title: "Visible", atTop: false)
        _ = try store.archiveTask(id: archived.id)
        let task = try store.createTask(laneId: source.id, title: "Move", atTop: false)
        let suite = "OpenBoard-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = AppModel(store: store, storePath: ":memory:", defaults: defaults)
        model.destination = .project(project.id)
        let revision = model.taskRevision
        let result = try await BoardMoveWriter(store: store).move(task.id, to: target.id, at: 1).get()
        model.acceptBoardMove(result, ifUnchangedSince: revision)
        XCTAssertEqual(model.tasks(in: target), try store.tasks(projectId: project.id).filter { $0.laneId == target.id })
    }

    @MainActor func testBlockedWriteDoesNotBlockMainActor() async throws {
        enum Failure: Error { case timedOut }
        let gate = DispatchSemaphore(value: 0)
        let started = AsyncStream<Void>.makeStream()
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "Slow write")
        let lanes = try store.lanes(projectId: project.id)
        let source = try XCTUnwrap(lanes.first { $0.status == .todo })
        let target = try XCTUnwrap(lanes.first { $0.status == .doing })
        let task = try store.createTask(laneId: source.id, title: "Move", atTop: false)
        let writer = BoardMoveWriter { id, laneID, index in
            started.continuation.yield(())
            guard gate.wait(timeout: .now() + 5) == .success else { return .failure(Failure.timedOut) }
            return Result {
                let saved = try store.moveTask(id: id, laneId: laneID, index: UInt32(index))
                return BoardMoveResult(task: saved, destination: try store.tasks(projectId: project.id))
            }
        }
        let write = Task { await writer.move(task.id, to: target.id, at: 0) }
        var iterator = started.stream.makeAsyncIterator()
        _ = await iterator.next()
        // This MainActor continuation releases a worker that is synchronously blocked. If the
        // operation accidentally moves onto MainActor, the gate times out and the test fails.
        try await Task.sleep(for: .milliseconds(150))
        gate.signal()
        let saved = try await write.value.get()
        XCTAssertEqual(saved.task.laneId, target.id)
        started.continuation.finish()
    }

}
