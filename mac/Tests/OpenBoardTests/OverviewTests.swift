import AppKit
import OpenBoardCore
import SwiftUI
import XCTest
@testable import OpenBoard

final class OverviewTests: XCTestCase {
    @MainActor private func sample() throws -> [TaskItem] {
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "First")
        func add(_ title: String, _ status: TaskStatus, due: String? = nil) throws {
            let lane = try XCTUnwrap(store.lanes(projectId: project.id).first { $0.status == status })
            var task = try store.createTask(laneId: lane.id, title: title, atTop: false)
            let base = task
            task.dueDate = due
            _ = try store.updateTaskFrom(base: base, edited: task)
        }
        try add("someday", .backlog)
        try add("planned", .todo, due: "2027-03-05")
        try add("late", .todo, due: "2026-12-18")
        try add("later than late", .doing, due: "2026-12-01")
        try add("started", .doing)
        try add("today", .todo, due: "2026-12-20")
        try add("over", .done, due: "2026-12-01")
        return try store.tasks(projectId: project.id)
    }

    @MainActor func testReport() throws {
        let tasks = try sample()
        let report = ProjectReport(tasks, day: "2026-12-20")
        XCTAssertEqual(report.tasks.count, tasks.count)
        XCTAssertEqual(report.tasks.map(\.status), [.done, .doing, .doing, .todo, .todo, .todo, .backlog])
        XCTAssertEqual(Set(report.late.map(\.title)), ["late", "later than late"])
        XCTAssertEqual(report.summary, "One of seven things is done. Two are late.")
        func summary(_ titles: Set<String>) -> String { ProjectReport(tasks.filter { titles.contains($0.title) }, day: "2026-12-20").summary }
        XCTAssertEqual(summary(["over"]), "The one thing here is done.")
        XCTAssertEqual(summary(["started"]), "One thing to do, not done yet.")
        XCTAssertEqual(summary(["started", "late"]), "Two things to do, none of them done yet. One is late.")
    }

    @MainActor func testEveryItemIsOnceInTheStory() throws {
        let tasks = try sample()
        let story = ProjectStory(tasks, day: "2026-12-20", dayOf: { _ in "2026-11-02" })
        XCTAssertEqual(story.steps.map(\.moment), [.done, .late, .today, .coming, .someday])
        XCTAssertEqual(story.steps[1].tasks.map(\.title), ["later than late", "late"])
        XCTAssertEqual(Set(story.steps[2].tasks.map(\.title)), ["started", "today"])
        XCTAssertEqual(story.steps.flatMap(\.tasks).map(\.id).sorted(), tasks.map(\.id).sorted())
        XCTAssertEqual(ProjectStory(tasks, day: "2026-12-20", dayOf: { _ in "2026-12-20" }).steps[0].title, "Done today")
        XCTAssertEqual(ProjectStory([], day: "2026-12-20").steps.map(\.moment), [.today])
    }

    @MainActor func testEveryItemIsOnceOnTheMap() throws {
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "First")
        let lane = try XCTUnwrap(store.lanes(projectId: project.id).first)
        let module = try store.createModule(projectId: project.id, name: "Launch", description: "")
        for (title, kind, inModule) in [("a", TaskKind.task, true), ("b", .bug, false), ("c", .bug, true)] {
            let base = try store.createTask(laneId: lane.id, title: title, atTop: false)
            var task = base
            task.kind = kind
            task.moduleId = inModule ? module.id : nil
            _ = try store.updateTaskFrom(base: base, edited: task)
        }
        let tasks = try store.tasks(projectId: project.id)
        XCTAssertEqual(MapRow.rows(modules: [module], tasks: tasks), [.module(module.id), .noModule])
        XCTAssertEqual(MapRow.rows(modules: [module], tasks: tasks.filter { $0.moduleId != nil }), [.module(module.id)])
        XCTAssertEqual(Set(MapRow.rows(modules: [], tasks: tasks)), [.kind(.task), .kind(.bug)])
        for modules in [[module], []] {
            let rows = MapRow.rows(modules: modules, tasks: tasks)
            for task in tasks { XCTAssertEqual(rows.filter { $0.holds(task, modules: modules) }.count, 1) }
        }
    }

    @MainActor func testTileColors() throws {
        for set in TileColors.sets {
            XCTAssertEqual(TileColors(rawValue: set.colors.rawValue), set.colors)
            XCTAssertEqual(Set(set.colors.hexes).count, TaskKind.all.count, set.name)
            // A bug is on the red side of every set.
            let hue = set.colors[.bug].hue
            XCTAssertTrue(hue < 0.06 || hue > 0.9, "\(set.name) \(hue)")
        }
        XCTAssertNil(TileColors(rawValue: "#112233,#445566"))
        XCTAssertNil(TileColors(rawValue: "red,green,blue,pink"))
        var mine = TileColors.standard
        mine[.bug] = try XCTUnwrap(HSB(hex: "#00AA88"))
        XCTAssertEqual(mine.hexes.last, "#00AA88")
        XCTAssertEqual(mine.hexes.dropLast(), TileColors.standard.hexes.dropLast())
    }

    /// Every picture to choose is in the folder that goes into the app.
    @MainActor func testPicturesAreThere() {
        let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Resources/TilePictures")
        for name in TilePictures.all { XCTAssertNotNil(NSImage(contentsOf: folder.appendingPathComponent("\(name).png")), name) }
        XCTAssertEqual(Set(TilePictures.all).count, TilePictures.all.count)
    }

    @MainActor func testChoosingPictures() {
        var choice = TilePictureChoice.standard
        XCTAssertEqual(TilePictureChoice(rawValue: choice.rawValue), choice)
        XCTAssertTrue(choice.takesTurns(.bug))
        // One Picture: a click makes it the one.
        choice.setTakesTurns(false, for: .bug)
        XCTAssertEqual(choice[.bug], ["beetle"])
        choice.choose("robot", for: .bug)
        XCTAssertEqual(choice[.bug], ["robot"])
        XCTAssertEqual(TilePictureChoice(rawValue: choice.rawValue), choice)
        // Each keeps its pictures while the other shows.
        choice.setTakesTurns(true, for: .bug)
        XCTAssertEqual(choice[.bug], ["beetle", "honeybee", "bug"])
        XCTAssertEqual(TilePictureChoice(rawValue: choice.rawValue), choice)
        // Taking turns, a click adds a picture at the end or takes it away.
        choice.choose("fire", for: .bug)
        choice.choose("beetle", for: .bug)
        XCTAssertEqual(choice[.bug], ["honeybee", "bug", "fire"])
        choice.setTakesTurns(false, for: .bug)
        XCTAssertEqual(choice[.bug], ["robot"])
        choice.setTakesTurns(true, for: .bug)
        // Taking away the last one goes back to One Picture, with that one.
        for name in ["honeybee", "bug", "fire"] { choice.choose(name, for: .bug) }
        XCTAssertEqual(choice[.bug], ["fire"])
        XCTAssertFalse(choice.takesTurns(.bug))
        XCTAssertEqual(TilePictureChoice(rawValue: choice.rawValue), choice)
        XCTAssertEqual(choice[.task], TilePictureChoice.standard[.task])
        // Saved before there was a choice: several pictures took turns, one was the one.
        let old = TilePictureChoice(rawValue: "memo,rocket+gear,gear,bug")
        XCTAssertEqual(old?.takesTurns(.feature), true)
        XCTAssertEqual(old?[.feature], ["rocket", "gear"])
        XCTAssertEqual(old?.takesTurns(.task), false)
        XCTAssertEqual(old?[.task], ["memo"])
        XCTAssertNil(TilePictureChoice(rawValue: "memo,rocket"))
        // A kind whose pictures are all unknown gets the standard ones; the others keep theirs.
        let unknown = TilePictureChoice(rawValue: "memo,rocket,gear,no_such_picture")
        XCTAssertEqual(unknown?[.bug], TilePictureChoice.standard[.bug])
        XCTAssertEqual(unknown?[.feature], ["rocket"])
        XCTAssertEqual(TilePictureChoice(rawValue: "1|memo|memo,n||,1|gear|gear,1|bug|bug")?[.feature], TilePictureChoice.standard[.feature])
    }

    @MainActor func testPicturesGoRoundEvenly() throws {
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "Turns")
        let lane = try XCTUnwrap(try store.lanes(projectId: project.id).first { $0.status == .todo })
        // Four bugs whose numbers all leave the same remainder by four, with tasks between them.
        var bugs: [TaskItem] = []
        for index in 0..<16 {
            var task = try store.createTask(laneId: lane.id, title: "Item \(index)", atTop: false)
            if index % 4 == 1 {
                task.kind = .bug
                task = try store.updateTask(task: task)
                bugs.append(task)
            }
        }
        var choice = TilePictureChoice.standard
        choice.choose("lady_beetle", for: .bug)
        let turns = TileTurns(try store.tasks(projectId: project.id))
        let look = TileLook(pictures: choice)
        let pictures = bugs.map { look.pictureName(.bug, turn: turns.turn(of: $0)) }
        XCTAssertEqual(pictures, ["beetle", "honeybee", "bug", "lady_beetle"])
        XCTAssertNil(TileLook(art: .shapes).pictureName(.bug, turn: 0), "shapes have no picture")
    }

    @MainActor func testArchivedItemsKeepTheirTurn() throws {
        _ = NSApplication.shared
        let store = try ProjectStore.open(path: ":memory:")
        let suite = "OpenBoard-turns-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let project = try store.createProject(name: "Turns")
        let lane = try XCTUnwrap(try store.lanes(projectId: project.id).first { $0.status == .todo })
        let first = try store.createTask(laneId: lane.id, title: "First", atTop: false)
        let second = try store.createTask(laneId: lane.id, title: "Second", atTop: false)
        let model = AppModel(store: store, storePath: ":memory:", defaults: defaults)
        model.destination = .project(project.id)
        model.reload()
        XCTAssertEqual(model.tileTurns(for: project).turn(of: second), 1)
        // Archived, the first still counts: the second keeps its picture.
        _ = try store.archiveTask(id: first.id)
        model.reload()
        XCTAssertEqual(model.tileTurns(for: project).turn(of: second), 1)
        // Deleted for good, it no longer does.
        model.deleteTask(first)
        XCTAssertEqual(model.tileTurns(for: project).turn(of: second), 0)
    }

    @MainActor func testTilesFitAndFindThePointer() {
        for count in [1, 2, 7, 10, 23, 60, 250, 900] {
            for width in stride(from: CGFloat(260), through: 1100, by: 140) {
                let grid = TileGrid(count: count, width: width)
                XCTAssertGreaterThanOrEqual(grid.side, 10)
                XCTAssertLessThanOrEqual(grid.rect(min(count, grid.columns) - 1).maxX, width + 0.5, "\(count) in \(width)")
                for index in 0..<count {
                    XCTAssertEqual(grid.index(at: CGPoint(x: grid.rect(index).midX, y: grid.rect(index).midY)), index)
                }
                XCTAssertNil(grid.index(at: CGPoint(x: -3, y: 5)))
                XCTAssertNil(grid.index(at: CGPoint(x: 5, y: grid.height + 20)))
                if count > grid.columns, grid.side > 12 { XCTAssertLessThanOrEqual(grid.height, 250.5) }
            }
        }
        XCTAssertEqual(TileGrid(count: 10, width: 864).columns, 10)
    }
}
