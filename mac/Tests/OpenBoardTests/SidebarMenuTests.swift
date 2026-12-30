import AppKit
import OpenBoardCore
import XCTest
@testable import OpenBoard

final class SidebarMenuTests: XCTestCase {
    @MainActor private func makeModel() throws -> (AppModel, Project) {
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "Website")
        let suite = "OpenBoard-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        addTeardownBlock { UserDefaults.standard.removePersistentDomain(forName: suite) }
        return (AppModel(store: store, storePath: ":memory:", defaults: defaults), project)
    }

    @MainActor func testSidebarFallbackOmitsProjectArchiveAndDelete() throws {
        let (model, project) = try makeModel()

        let titles = ProjectMenu.items(model: model, project: project).compactMap { $0?.title }
        XCTAssertTrue(titles.contains("Archive Project"))
        XCTAssertTrue(titles.contains("Delete Project…"))

        // SwiftUI can miss a right-click on a label. The fallback doesn't know which row was hit.
        let fallback = try XCTUnwrap(model.sidebarFallbackMenu())
        let unsafeTitles = Set(["Archive", "Archive Project", "Delete…", "Delete Project…"])
        XCTAssertTrue(unsafeTitles.isDisjoint(with: fallback.items.map(\.title)))
    }

    @MainActor func testLabelPromptReplacesProjectDeletionAndCancelsSafely() throws {
        let (model, project) = try makeModel()
        let label = try model.store.createLabel(projectId: project.id, name: "Design", color: "pink")

        model.projectPendingDeletion = project
        model.labelPendingDeletion = label
        XCTAssertNil(model.projectPendingDeletion)
        XCTAssertEqual(model.labelPendingDeletion?.id, label.id)
        XCTAssertTrue(model.isPresentingSomething)

        model.labelPendingDeletion = nil
        XCTAssertFalse(model.isPresentingSomething)
        XCTAssertEqual(try model.store.labels(projectId: project.id).map(\.id), [label.id])
    }
}
