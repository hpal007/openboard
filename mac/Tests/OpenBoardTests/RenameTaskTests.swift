import AppKit
import OpenBoardCore
import XCTest
@testable import OpenBoard

final class RenameTaskTests: XCTestCase {
    @MainActor func testRenameEditsInPlaceOnlyWhereTheRowHasAField() throws {
        _ = NSApplication.shared
        let store = try ProjectStore.open(path: ":memory:")
        let suite = "OpenBoard-rename-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let project = try store.createProject(name: "Rename")
        let lane = try XCTUnwrap(try store.lanes(projectId: project.id).first { $0.status == .todo })
        let task = try store.createTask(laneId: lane.id, title: "Name me", atTop: false)
        let model = AppModel(store: store, storePath: ":memory:", defaults: defaults)

        model.destination = .project(project.id)
        model.projectTab = .workItems
        model.beginRename(task)
        XCTAssertEqual(model.renamingTaskID, task.id, "the board's card shows a field")
        XCTAssertNil(model.panelTitleTaskID)

        // Cards the board hides: a folded lane, the hidden Backlog column. Their title is edited in the panel.
        model.selectedTaskID = nil
        model.setFolded(true, lanes: [lane])
        model.beginRename(task)
        XCTAssertNil(model.renamingTaskID, "a folded lane shows no card")
        XCTAssertEqual(model.panelTitleTaskID, task.id)
        model.setFolded(false, lanes: [lane])
        let backlog = try XCTUnwrap(model.lanes.first { $0.status == .backlog })
        let waiting = try store.createTask(laneId: backlog.id, title: "Later", atTop: false)
        model.reload()
        defaults.set(false, forKey: SettingKey.showBacklogColumn)
        model.selectedTaskID = nil
        model.beginRename(waiting)
        XCTAssertNil(model.renamingTaskID, "the Backlog column is hidden")
        XCTAssertEqual(model.panelTitleTaskID, waiting.id)
        defaults.set(WorkLayout.list.rawValue, forKey: SettingKey.workLayout)
        model.selectedTaskID = nil
        model.beginRename(waiting)
        XCTAssertEqual(model.renamingTaskID, waiting.id, "the list shows every lane")
        defaults.removeObject(forKey: SettingKey.workLayout)

        model.selectedTaskID = nil
        for page in [{ model.destination = .home }, { model.destination = .project(project.id); model.projectTab = .overview }] {
            page()
            model.beginRename(task)
            XCTAssertEqual(model.selectedTaskID, task.id, "the panel opens")
            XCTAssertEqual(model.panelTitleTaskID, task.id, "its title takes the keyboard")
            XCTAssertNil(model.renamingTaskID, "nothing waits for a field that isn't there")
            model.selectedTaskID = nil
            XCTAssertNil(model.panelTitleTaskID, "closing the panel drops the request")
        }
    }
}
