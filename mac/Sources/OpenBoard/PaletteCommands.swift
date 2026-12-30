import OpenBoardCore
import SwiftUI

/// An action ⌘K can run, like Arc's Command Bar: app commands, the current project's commands, and
/// commands for the selected work item. A query matches a command when every word starts a word of
/// its title (or its extra keywords).
struct PaletteCommand: Identifiable {
    let id: String
    let title: String
    let symbol: String
    var shortcut: String?
    var keywords = ""
    let run: (AppModel) -> Void

    func matches(_ words: [String]) -> Bool {
        let haystack = (title + " " + keywords).lowercased()
            .split(whereSeparator: { !$0.isLetter && !$0.isNumber })
        return words.allSatisfy { word in haystack.contains { $0.hasPrefix(word) } }
    }

    /// Every command that makes sense right now.
    static func available(in model: AppModel) -> [PaletteCommand] {
        var commands: [PaletteCommand] = [
            PaletteCommand(id: "new-task", title: String(localized: "New Work Item…"), symbol: "square.and.pencil", shortcut: "⌘N",
                           keywords: "create add task issue") { $0.beginNewTask() },
            PaletteCommand(id: "new-project", title: String(localized: "New Project…"), symbol: "plus.square", shortcut: "⇧⌘N",
                           keywords: "create add space") { $0.beginNewProject() },
            PaletteCommand(id: "home", title: String(localized: "Go to Home"), symbol: "house", shortcut: "⌘0") { $0.destination = .home },
            PaletteCommand(id: "all-projects", title: String(localized: "All Projects…"), symbol: "list.bullet", shortcut: "⌘P",
                           keywords: "list switch go projects") { $0.showProjectList() },
            PaletteCommand(id: "manage", title: String(localized: "Manage Projects…"), symbol: "folder.badge.gearshape", shortcut: "⌥⌘P",
                           keywords: "archive restore reorder") { $0.isManagingProjects = true },
            PaletteCommand(
                id: "sidebar", title: model.isSidebarVisible ? String(localized: "Hide Sidebar") : String(localized: "Show Sidebar"),
                symbol: "sidebar.leading", shortcut: "⌘S", keywords: "toggle"
            ) { $0.toggleSidebar() },
            PaletteCommand(
                id: "frame", title: model.showsPageFrame ? String(localized: "Hide Page Frame") : String(localized: "Show Page Frame"),
                symbol: "rectangle.inset.filled", shortcut: "⌥⌘F", keywords: "toggle border window"
            ) { $0.showsPageFrame.toggle() },
            PaletteCommand(id: "connectors", title: String(localized: "Show Connectors"), symbol: "puzzlepiece.extension", shortcut: "⇧⌘K",
                           keywords: "sync integration settings") { $0.showConnectors() },
        ]
        if model.runsConnectors, !model.connectors.isEmpty {
            commands.append(PaletteCommand(id: "run-connectors", title: String(localized: "Run All Connectors"), symbol: "arrow.triangle.2.circlepath",
                                           shortcut: "⌥⌘R", keywords: "sync now") { $0.runAllConnectors() })
        }

        for (index, style) in HomeStyle.allCases.enumerated() {
            commands.append(PaletteCommand(id: "home-\(style)", title: String(localized: "Home Page: \(style.title)"), symbol: style.symbol,
                                           shortcut: "⌃⌘\(index + 1)", keywords: "today overview dashboard layout") {
                $0.defaults.set(style.rawValue, forKey: SettingKey.homeStyle)
                $0.destination = .home
            })
        }

        if let project = model.spaceProject {
            let name = project.name
            commands += [
                PaletteCommand(id: "theme", title: String(localized: "Edit Theme of \(name)…"), symbol: "paintpalette", shortcut: "⇧⌘T",
                               keywords: "color colour gradient grain") { $0.editTheme(of: project) },
                PaletteCommand(id: "icon", title: String(localized: "Change Icon of \(name)…"), symbol: "face.smiling", shortcut: "⌃⌘I",
                               keywords: "emoji symbol") { $0.changeIcon(of: project) },
                PaletteCommand(id: "rename-project", title: String(localized: "Rename \(name)"), symbol: "pencil", shortcut: "⌃⌘R",
                               keywords: "project") { $0.beginRename(project) },
                PaletteCommand(id: "settings", title: String(localized: "Project Settings for \(name)…"), symbol: "gearshape", shortcut: "⌥⌘,",
                               keywords: "key labels") { $0.projectBeingEdited = project },
                PaletteCommand(id: "module", title: String(localized: "New Module in \(name)…"), symbol: "shippingbox", shortcut: "⌃⌘M",
                               keywords: "create") { $0.newModule(in: project) },
                PaletteCommand(id: "archived-items", title: String(localized: "Archived Work Items in \(name)…"), symbol: "archivebox",
                               keywords: "restore") { $0.archiveProjectID = project.id },
                PaletteCommand(id: "archive", title: String(localized: "Archive \(name)"), symbol: "archivebox", shortcut: "⌃⌘A") {
                    $0.archiveProject(project)
                },
            ]
            for (index, style) in OverviewStyle.allCases.enumerated() {
                commands.append(PaletteCommand(id: "overview-\(style)", title: String(localized: "Overview: \(style.title)"), symbol: style.symbol,
                                               shortcut: "⌥⌘\(index + 1)", keywords: "progress project layout") { model in
                    model.defaults.set(style.rawValue, forKey: SettingKey.overviewStyle)
                    model.destination = .project(project.id)
                    model.projectTab = .overview
                })
            }
            for (index, tab) in ProjectTab.allCases.enumerated() {
                commands.append(PaletteCommand(id: "tab-\(tab)", title: String(localized: "Go to \(tab.title)"), symbol: tab.symbol,
                                               shortcut: "⌘\(index + 1)", keywords: name) { model in
                    model.destination = .project(project.id)
                    model.projectTab = tab
                })
            }
            for layout in WorkLayout.allCases {
                commands.append(PaletteCommand(id: "layout-\(layout)", title: String(localized: "Show Work Items as \(layout.title)"),
                                               symbol: layout.symbol, keywords: "board view layout") { model in
                    model.defaults.set(layout.rawValue, forKey: SettingKey.workLayout)
                    model.destination = .project(project.id)
                    model.projectTab = .workItems
                })
            }
            let foldable = model.foldableLanes
            for lane in foldable {
                let isFolded = model.isFolded(lane)
                commands.append(PaletteCommand(id: "fold-\(lane.id)", title: isFolded ? String(localized: "Unfold \(lane.name)") : String(localized: "Fold \(lane.name)"),
                                               symbol: isFolded ? "chevron.forward" : "chevron.down",
                                               shortcut: lane.status == .backlog ? "⌥⌘B" : nil,
                                               keywords: "lane column board collapse hide show") {
                    $0.setFolded(!isFolded, lanes: [lane])
                })
            }
            if foldable.contains(where: model.isFolded) {
                commands.append(PaletteCommand(id: "unfold-all", title: String(localized: "Unfold All Lanes"), symbol: "chevron.forward.2",
                                               shortcut: "⌥⇧⌘B", keywords: "lanes columns board expand show") {
                    $0.setFolded(false, lanes: foldable)
                })
            }
            for (index, group) in SwimlaneGroup.allCases.enumerated() {
                commands.append(PaletteCommand(id: "swimlanes-\(group)", title: String(localized: "Swimlanes: \(group.title)"),
                                               symbol: "rectangle.grid.1x2", shortcut: "⌃⌥\(index + 1)",
                                               keywords: "board group rows") { model in
                    model.defaults.set(group.rawValue, forKey: SettingKey.swimlanes)
                    model.defaults.set(WorkLayout.kanban.rawValue, forKey: SettingKey.workLayout)
                    model.destination = .project(project.id)
                    model.projectTab = .workItems
                })
            }
        }

        for project in model.projects {
            commands.append(PaletteCommand(id: "switch-\(project.id)", title: String(localized: "Switch to \(project.name)"),
                                           symbol: "arrow.left.arrow.right", keywords: project.key + " project space") {
                $0.pager.show(project.id, model: $0)
            })
        }

        if let task = model.selectedTask {
            let id = model.identifier(of: task)
            commands += [
                PaletteCommand(id: "task-rename", title: String(localized: "Rename \(id)"), symbol: "pencil", shortcut: "⇧⌘R",
                               keywords: "title task") { $0.beginRename(task) },
                PaletteCommand(id: "task-add-link", title: String(localized: "Add Link to \(id)…"), symbol: "link", shortcut: "⌘L",
                               keywords: "blocks relates evidence dependency") { $0.taskAddingLink = task },
                PaletteCommand(id: "task-attach-file", title: String(localized: "Attach File to \(id)…"), symbol: "paperclip", shortcut: "⇧⌘A",
                               keywords: "attachment upload add file") { $0.chooseAttachments(for: task) },
                PaletteCommand(id: "task-done", title: String(localized: "Mark \(id) as Done"), symbol: "checkmark.circle", shortcut: "⌘↩",
                               keywords: "complete finish close") { $0.setStatus(.done, of: task) },
                PaletteCommand(id: "task-pin", title: model.isPinned(.task, task.id, in: task.projectId)
                                   ? String(localized: "Unpin \(id) from Sidebar") : String(localized: "Pin \(id) to Sidebar"),
                               symbol: "pin", keywords: "task") { model in
                    if model.isPinned(.task, task.id, in: task.projectId) {
                        model.unpin(.task, task.id)
                    } else {
                        model.pin(.task, task.id)
                    }
                },
                PaletteCommand(id: "task-archive", title: String(localized: "Archive \(id)"), symbol: "archivebox",
                               keywords: "hide remove task") { $0.archiveTask(task) },
                PaletteCommand(id: "task-delete", title: String(localized: "Delete \(id)…"), symbol: "trash", keywords: "remove task") {
                    $0.requestDelete(task)
                },
            ]
            if task.agentSession.holds {
                commands.append(PaletteCommand(id: "task-release", title: String(localized: "Release \(id) from \(task.agent)"),
                                               symbol: "sparkles", shortcut: "⌥⌘L", keywords: "agent claim unclaim") {
                    $0.releaseTask(task)
                })
            }
            for lane in model.lanes(forProject: task.projectId) where lane.id != task.laneId {
                commands.append(PaletteCommand(id: "task-lane-\(lane.id)", title: String(localized: "Move \(id) to \(lane.name)"),
                                               symbol: lane.status.symbol, keywords: "status lane") {
                    $0.moveTask(task.id, to: lane, at: 0)
                })
            }
            for priority in Priority.all where priority != task.priority {
                commands.append(PaletteCommand(id: "task-priority-\(priority)", title: String(localized: "Set \(id) Priority to \(priority.title)"),
                                               symbol: "chart.bar", keywords: "urgent important") {
                    $0.setPriority(priority, of: task)
                })
            }
        }
        return commands
    }
}
