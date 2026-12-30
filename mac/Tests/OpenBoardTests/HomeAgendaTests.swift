import AppKit
import OpenBoardCore
import SwiftUI
import XCTest
@testable import OpenBoard

final class HomeAgendaTests: XCTestCase {
    @MainActor func testEveryItemIsInOneGroup() throws {
        let store = try ProjectStore.open(path: ":memory:")
        let first = try store.createProject(name: "First"), second = try store.createProject(name: "Second")
        func add(_ project: Project, _ title: String, _ status: TaskStatus, due: String? = nil, priority: Priority = .noPriority) throws {
            let lane = try XCTUnwrap(store.lanes(projectId: project.id).first { $0.status == status })
            var task = try store.createTask(laneId: lane.id, title: title, atTop: false)
            let base = task
            task.dueDate = due
            task.priority = priority
            _ = try store.updateTaskFrom(base: base, edited: task)
        }
        try add(first, "late", .todo, due: "2026-12-18")
        try add(first, "later than late", .doing, due: "2026-12-01")
        try add(first, "today", .doing, due: "2026-12-20")
        try add(second, "last day", .todo, due: "2026-12-26")
        try add(second, "after the week", .todo, due: "2026-12-27")
        try add(first, "started", .doing)
        try add(first, "next a", .todo)
        try add(first, "next urgent", .todo, priority: .urgent)
        try add(second, "next b", .todo)
        try add(first, "someday", .backlog)
        try add(first, "over", .done, due: "2026-12-19")
        let tasks = try store.tasks(projectId: second.id) + store.tasks(projectId: first.id)
        let agenda = HomeAgenda(tasks: tasks, projectIDs: [first.id, second.id], day: "2026-12-20", horizon: "2026-12-26")
        XCTAssertEqual(agenda.late.map(\.title), ["later than late", "late"])
        XCTAssertEqual(agenda.today.map(\.title), ["today"])
        XCTAssertEqual(agenda.comingUp.map(\.title), ["last day"])
        XCTAssertEqual(agenda.started.map(\.title), ["started"])
        XCTAssertEqual(agenda.next.map(\.title), ["next urgent", "after the week", "next a", "next b"])
        XCTAssertEqual(Set(agenda.queue.map(\.id)).count, agenda.queue.count)
        XCTAssertEqual(agenda.openCounts, [first.id: 7, second.id: 3])
        XCTAssertEqual(agenda.summary, "Two things are late and one is due today.")
        XCTAssertEqual(HomeAgenda(tasks: [], projectIDs: []).summary, "Nothing is left to do.")
        func summary(_ titles: Set<String>) -> String {
            HomeAgenda(tasks: tasks.filter { titles.contains($0.title) }, projectIDs: [first.id, second.id], day: "2026-12-20", horizon: "2026-12-26").summary
        }
        XCTAssertEqual(summary(["started"]), "Nothing is due today, and one thing is in progress.")
        XCTAssertEqual(summary(["next a"]), "Nothing is late and nothing is due today.")
        XCTAssertEqual(summary(["late"]), "One thing is late, and nothing is due today.")
        XCTAssertEqual(summary(["today"]), "One thing is due today.")
    }

    @MainActor func testFilter() throws {
        let store = try ProjectStore.open(path: ":memory:")
        let first = try store.createProject(name: "First"), second = try store.createProject(name: "Second")
        func add(_ project: Project, _ title: String, _ kind: TaskKind, _ priority: Priority) throws -> TaskItem {
            let lane = try XCTUnwrap(store.lanes(projectId: project.id).first)
            let base = try store.createTask(laneId: lane.id, title: title, atTop: false)
            var task = base
            task.kind = kind
            task.priority = priority
            return try store.updateTaskFrom(base: base, edited: task)
        }
        let tasks = [try add(first, "a", .bug, .urgent), try add(first, "b", .task, .low), try add(second, "c", .bug, .noPriority)]
        func shown(_ filter: HomeFilter, blocked: Set<String> = []) -> [String] {
            tasks.filter { filter.matches($0, blocked: blocked) }.map(\.title)
        }
        XCTAssertEqual(shown(HomeFilter()), ["a", "b", "c"])
        XCTAssertFalse(HomeFilter().isActive)
        XCTAssertEqual(shown(HomeFilter(projectID: first.id)), ["a", "b"])
        XCTAssertEqual(shown(HomeFilter(kinds: [.bug])), ["a", "c"])
        XCTAssertEqual(shown(HomeFilter(projectID: first.id, kinds: [.bug], onlyImportant: true)), ["a"])
        XCTAssertEqual(shown(HomeFilter(onlyBlocked: true), blocked: [tasks[1].id]), ["b"])
        XCTAssertEqual(shown(HomeFilter(onlyWithAgents: true)), [])
        XCTAssertEqual(HomeFilter(projectID: first.id, kinds: [.bug, .task], onlyBlocked: true).count, 3)
    }

    func testProjectsShareTheWidth() {
        XCTAssertEqual(ShareRow.widths([8, 4, 3], in: 900, spacing: 0, minWidth: 100), [[480, 240, 180]])
        // One would be too narrow: it gets the minimum and the others share the rest.
        XCTAssertEqual(ShareRow.widths([18, 1, 1], in: 600, spacing: 0, minWidth: 100), [[400, 100, 100]])
        XCTAssertEqual(ShareRow.widths([1, 1, 1], in: 250, spacing: 10, minWidth: 100).map(\.count), [2, 1])
        XCTAssertEqual(ShareRow.widths([], in: 250, spacing: 10, minWidth: 100), [])
        for count in 1...9 {
            for width in stride(from: CGFloat(60), through: 1500, by: 90) {
                for row in ShareRow.widths((1...count).map { CGFloat($0 * $0) }, in: width, spacing: 8, minWidth: 148) {
                    XCTAssertEqual(row.reduce(0, +) + 8 * CGFloat(row.count - 1), max(width, 0), accuracy: 0.01)
                }
            }
        }
    }

    @MainActor func testWordsAreReadableOnEveryProjectColor() {
        for scheme in [ColorScheme.light, .dark] {
            var environment = EnvironmentValues()
            environment.colorScheme = scheme
            for token in Palette.tokens {
                let field = FieldColor(Palette.color(token), in: environment)
                XCTAssertGreaterThanOrEqual(FieldColor.contrastWithWhite(NSColor(field.base)), 4.5, "\(token) \(scheme)")
                XCTAssertGreaterThanOrEqual(FieldColor.contrastWithWhite(NSColor(field.light)), 3.9, "\(token) \(scheme) lit")
            }
        }
    }
}
