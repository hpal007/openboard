import Foundation
import OpenBoardCore
import SwiftUI

/// Projects, their labels, modules, and lanes.
extension AppModel {
    // MARK: Folded lanes

    func isFolded(_ lane: Lane) -> Bool {
        defaults.choice(SettingKey.foldedLanes, default: FoldedLanes()).contains(lane)
    }

    /// The lanes the open board shows as columns, which are the ones that can fold. None in List view, on
    /// another tab, or away from a project; no Backlog when its column is hidden.
    var foldableLanes: [Lane] {
        foldableLanes(layout: defaults.choice(SettingKey.workLayout, default: WorkLayout.kanban),
                      showsBacklog: defaults.object(forKey: SettingKey.showBacklogColumn) as? Bool ?? true)
    }

    func foldableLanes(layout: WorkLayout, showsBacklog: Bool) -> [Lane] {
        guard case .project = destination, projectTab == .workItems, layout == .kanban else { return [] }
        return showsBacklog ? lanes : boardLanes
    }

    /// The half-typed title of a new task in `lane`. Each lane keeps its own, so closing one lane's empty
    /// field leaves another's alone.
    func newTaskTitle(in lane: Lane) -> String {
        newTaskTitles[lane.id] ?? ""
    }

    func setNewTaskTitle(_ title: String, in lane: Lane) {
        newTaskTitles[lane.id] = title.isEmpty ? nil : title
    }

    /// Folds lanes on the board to a strip without cards, or opens them again. What was open from a lane
    /// closes with it, so folding hides its work items; a new-task field that was open waits with its
    /// half-typed title and opens again with its lane, unless another lane's field is open by then,
    /// swimlanes hide the field, or the lane only opens to show an item (`reopensField`). Only one field
    /// is open at a time: the other lanes keep their titles for their + button.
    func setFolded(_ isFolded: Bool, lanes: [Lane], reopensField: Bool = true) {
        var folded = defaults.choice(SettingKey.foldedLanes, default: FoldedLanes())
        for lane in lanes { folded.set(lane, folded: isFolded) }
        let ids = Set(lanes.map(\.id))
        if isFolded {
            if let id = addingTaskInLaneID, ids.contains(id) {
                if !newTaskTitle(in: lanes.first { $0.id == id }!).isEmpty { lanesFoldedWhileTyping.insert(id) }
                addingTaskInLaneID = nil
            }
            if let task = selectedTask, ids.contains(task.laneId) { selectedTaskID = nil }
        } else {
            let waiting = lanes.filter { lanesFoldedWhileTyping.contains($0.id) }
            lanesFoldedWhileTyping.subtract(ids)
            if reopensField, addingTaskInLaneID == nil,
               defaults.choice(SettingKey.swimlanes, default: SwimlaneGroup.none) == .none,
               let lane = waiting.first(where: { !newTaskTitle(in: $0).isEmpty }) {
                addingTaskInLaneID = lane.id
            }
        }
        defaults.set(folded.rawValue, forKey: SettingKey.foldedLanes)
    }

    // MARK: Projects

    /// Slides the sidebar to the New Project page (⇧⌘N, the + button, or a swipe past the last project).
    func beginNewProject() {
        isSidebarVisible = true
        guard projectDraft == nil else {
            pager.show(SpacePager.draftID, model: self)
            return
        }
        pager.finishPending(model: self)
        pager.hold(pager.currentID(model: self))
        startProjectDraft()
        pager.show(SpacePager.draftID, model: self)
    }

    private func startProjectDraft() {
        projectDraft = Project(
            id: SpacePager.draftID, name: "", notes: "", archived: false, sortOrder: 0, createdAt: 0,
            key: "", icon: "folder", color: Palette.tokens[projects.count % Palette.tokens.count],
            themeColors: [], themeMode: .auto, themeIntensity: 50, themeGrain: 0
        )
        draftKeyEdited = false
    }

    /// Called when a slide comes to rest on a page: opens that project, or the New Project form.
    /// Leaving the form cancels it.
    func landPager(on id: String) {
        if id == SpacePager.draftID {
            if projectDraft == nil { startProjectDraft() }
            return
        }
        if projectDraft != nil {
            projectDraft = nil
            if themeEditorProjectID == SpacePager.draftID { themeEditorProjectID = nil }
        }
        if destination != .project(id) { destination = .project(id) }
    }

    /// The key the New Project page will use: the typed one, or a free one made from the name.
    var draftKey: String {
        guard let draft = projectDraft else { return "" }
        if draftKeyEdited { return draft.key.uppercased() }
        return (try? store.suggestProjectKey(name: draft.name)) ?? ""
    }

    func createDraftProject() {
        guard let draft = projectDraft else { return }
        let new = NewProject(
            name: draft.name, key: draftKeyEdited ? draft.key : "", icon: draft.icon, color: draft.color,
            themeColors: draft.themeColors, themeMode: draft.themeMode,
            themeIntensity: draft.themeIntensity, themeGrain: draft.themeGrain
        )
        guard let project = attempt({ try store.createProjectFrom(draft: new) }) else { return }
        themeEditorProjectID = nil
        pager.finishPending(model: self)
        projectDraft = nil
        reload()
        destination = .project(project.id)
        projectTab = .overview
    }

    /// Slides back to the project the sidebar showed before; the form closes without saving.
    func cancelNewProject() {
        guard projectDraft != nil else { return }
        themeEditorProjectID = nil
        if let back = spaceID {
            pager.show(back, model: self)
        } else {
            projectDraft = nil
        }
    }

    func renameProject(_ project: Project, to name: String) {
        attempt { try store.renameProject(id: project.id, name: name) }
        reload()
    }

    /// Returns `false` and shows the error when the store rejects the change, for example a key in use.
    @discardableResult
    func updateProject(_ project: Project) -> Bool {
        let saved = attempt { try store.updateProject(project: project) } != nil
        reload()
        return saved
    }

    /// Saves the Project Settings sheet in one go: the project, renamed labels, a label typed but not
    /// yet added, and the linked repository (nil unlinks it). When the store refuses any of it
    /// nothing is written, and this returns false.
    func saveProjectSettings(
        _ project: Project, labels: [TaskLabel], newLabelName: String, newLabelColor: String, repository: String?
    ) -> Bool {
        let saved = attempt {
            try store.saveProjectSettings(
                project: project, labels: labels, newLabelName: newLabelName, newLabelColor: newLabelColor,
                repository: repository)
        } != nil
        reload()
        return saved
    }

    /// Opens the theme editor beside the sidebar, sliding to the project first if it isn't showing.
    /// The theme editor opens beside the sidebar. A peeking one stays as it is while the editor is open: shown
    /// beside the page instead, it would swap for the other copy, and the editor's anchor with it.
    func editTheme(of project: Project) {
        bringForward(project, showsSidebar: !isSidebarPeeking)
        themeEditorProjectID = project.id
    }

    /// Shows theme edits right away without saving them, so the sidebar and window follow the editor.
    func previewTheme(_ project: Project) {
        if project.id == SpacePager.draftID, var draft = projectDraft {
            draft.themeColors = project.themeColors
            draft.themeMode = project.themeMode
            draft.themeIntensity = project.themeIntensity
            draft.themeGrain = project.themeGrain
            if draft != projectDraft { projectDraft = draft }
            return
        }
        replaceLocally(project)
    }

    /// Saves the previewed theme of a project.
    func saveTheme(of projectID: String) {
        guard projectID != SpacePager.draftID, let project = project(withID: projectID) else { return }
        updateProject(project)
    }

    /// Moves a project to `index` in the sidebar order.
    func moveProject(_ projectID: String, to index: Int) {
        guard let moved = attempt({ try store.moveProject(id: projectID, index: UInt32(max(0, index))) }) else { return }
        replaceProjectsLocally(moved)
    }

    /// Every project, archived ones last, for Manage Projects.
    func allProjects() -> [Project] {
        attempt { try store.projects(includeArchived: true) } ?? []
    }

    func restoreProject(_ project: Project) {
        attempt { try store.setProjectArchived(id: project.id, archived: false) }
        reload()
    }

    /// Slides the sidebar to `project` if it isn't showing, for actions that open beside its page.
    func bringForward(_ project: Project, showsSidebar: Bool = true) {
        if showsSidebar { isSidebarVisible = true }
        if projectDraft != nil || spaceID != project.id || destination != .project(project.id) {
            pager.show(project.id, model: self)
        }
    }

    func beginRename(_ project: Project) {
        bringForward(project)
        renamingProjectID = project.id
    }

    func changeIcon(of project: Project) {
        bringForward(project)
        iconEditorProjectID = project.id
    }

    func newModule(in project: Project) {
        bringForward(project)
        destination = .project(project.id)
        isCreatingModule = true
    }

    func exportProjectJSON(_ project: Project) -> String? {
        attempt { try store.exportProjectJson(projectId: project.id) }
    }

    func archiveProject(_ project: Project) {
        attempt { try store.setProjectArchived(id: project.id, archived: true) }
        reload()
    }

    func deleteProject(_ project: Project) {
        attempt { try store.deleteProject(id: project.id) }
        reload()
    }

    // MARK: Labels

    func createLabel(named name: String, color: String, in project: Project) {
        attempt { try store.createLabel(projectId: project.id, name: name, color: color) }
        reloadTasks()
    }

    func updateLabel(_ label: TaskLabel) {
        attempt { try store.updateLabel(label: label) }
        reloadTasks()
    }

    func deleteLabel(_ label: TaskLabel) {
        attempt { try store.deleteLabel(id: label.id) }
        reloadTasks()
    }

    func toggle(_ label: TaskLabel, on task: TaskItem) {
        var ids = Set(task.labelIds)
        if ids.contains(label.id) { ids.remove(label.id) } else { ids.insert(label.id) }
        attempt { try store.setTaskLabels(taskId: task.id, labelIds: Array(ids)) }
        reloadTasks()
    }

    // MARK: Modules

    @discardableResult
    func saveModule(_ module: Module, isNew: Bool) -> Bool {
        let saved = isNew
            ? attempt { try store.createModule(projectId: module.projectId, name: module.name, description: module.description) } != nil
            : attempt { try store.updateModule(module: module) } != nil
        reloadTasks()
        return saved
    }

    func setModuleArchived(_ module: Module, archived: Bool) {
        attempt { try store.setModuleArchived(id: module.id, archived: archived) }
        reloadTasks()
    }

    func deleteModule(_ module: Module) {
        attempt { try store.deleteModule(id: module.id) }
        reloadTasks()
        reloadPins()
    }

    // MARK: Lanes

    func createLane(named name: String) {
        guard let project = selectedProject,
              attempt({ try store.createLane(projectId: project.id, name: name, status: .doing) }) != nil
        else { return }
        reloadTasks()
    }

    func renameLane(_ lane: Lane, to name: String) {
        attempt { try store.renameLane(id: lane.id, name: name) }
        reloadTasks()
    }

    func setStatus(_ status: TaskStatus, of lane: Lane) {
        attempt { try store.setLaneStatus(id: lane.id, status: status) }
        reloadTasks()
    }

    func canMove(_ lane: Lane, by offset: Int) -> Bool {
        guard let index = boardLanes.firstIndex(where: { $0.id == lane.id }) else { return false }
        return boardLanes.indices.contains(index + offset)
    }

    func move(_ lane: Lane, by offset: Int) {
        guard canMove(lane, by: offset),
              let index = boardLanes.firstIndex(where: { $0.id == lane.id })
        else { return }
        attempt { try store.moveLane(id: lane.id, index: UInt32(index + offset)) }
        reloadTasks()
    }

    /// Where a deleted lane's tasks go: the lane to its left, else to its right, else the backlog.
    func laneReceivingTasks(from lane: Lane) -> Lane? {
        let board = boardLanes
        guard let index = board.firstIndex(where: { $0.id == lane.id }) else { return nil }
        if index > 0 { return board[index - 1] }
        if index + 1 < board.count { return board[index + 1] }
        return backlogLane
    }

    func deleteLane(_ lane: Lane) {
        guard let target = laneReceivingTasks(from: lane) else { return }
        attempt { try store.deleteLane(id: lane.id, moveTasksTo: target.id) }
        reloadTasks()
    }
}
