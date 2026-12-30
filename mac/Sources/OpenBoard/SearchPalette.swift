import OpenBoardCore
import SwiftUI

/// ⌘K: searches every active project for projects, work items, and modules (ranking lives in
/// Rust, `search.rs`), and runs commands like Arc's Command Bar (`PaletteCommand`): "move", "new",
/// "hide sidebar", "set priority"... Up and Down move, Return opens or runs, Escape closes. With nothing
/// typed it lists the projects, so ⌘K also works as a project switcher. It also finds settings
/// (`SettingEntry`) and opens the Settings window at the one picked. It has a window of its own
/// (`SearchPanelHost`), to be dragged and to show results past the main window's edge.
struct SearchPalette: View {
    @Bindable var model: AppModel
    /// The window it is in, which these parts drag: the search row and the footer.
    let panel: SearchPanelState
    let openSettings: () -> Void
    @ViewState private var results: [SearchItem] = []
    @ViewState private var highlighted: String?
    @ViewState private var actionsFirst = false

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                PlainTextField(
                    placeholder: String(localized: "Search or run a command"), text: $model.searchQuery,
                    font: .preferredFont(forTextStyle: .title3), focusesOnAppear: true,
                    onSubmit: openHighlighted, onMove: { _ = move(by: $0) }, onCancel: close
                )
                if !model.searchQuery.isEmpty {
                    Button {
                        model.searchQuery = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                    }
                    .buttonStyle(.borderless)
                    .foregroundStyle(.tertiary)
                    .help("Clear")
                }
            }
            .padding(14)
            .contentShape(Rectangle())
            .pointerStyle(.grabIdle)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { panel.headerHeight = $0 }
            Divider()
            if results.isEmpty {
                Text(model.searchQuery.isEmpty ? String(localized: "Type to search.") : String(localized: "No matches for “\(model.searchQuery)”."))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 80)
            } else {
                list
            }
            footer
        }
        .modifier(SearchPanelSurface())
        .onChange(of: model.searchQuery, initial: true) { refresh() }
        .onExitCommand(perform: close)
    }

    private var list: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 1) {
                    ForEach(sections, id: \.self) { section in
                        let items = results.filter { $0.section == section }
                        if !items.isEmpty {
                            Text(section.title)
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 10)
                                .padding(.top, 8)
                                .padding(.bottom, 2)
                            ForEach(items) { item in
                                SearchRow(model: model, item: item, isHighlighted: item.id == highlighted)
                                    .id(item.id)
                                    .onTapGesture { open(item) }
                                    .onHover { if $0 { highlighted = item.id } }
                            }
                        }
                    }
                }
                .padding(6)
            }
            .frame(maxHeight: 420)
            .fixedSize(horizontal: false, vertical: true)
            .onChange(of: highlighted) {
                if let highlighted { proxy.scrollTo(highlighted) }
            }
        }
    }

    private var footer: some View {
        HStack(spacing: 14) {
            Label("Move", systemImage: "arrow.up.arrow.down")
            Label("Open", systemImage: "return")
            Label("Close", systemImage: "escape")
            Spacer()
            Text("Searches all projects and settings · runs commands")
        }
        .font(.caption)
        .foregroundStyle(.tertiary)
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .overlay(alignment: .top) { Divider() }
        .contentShape(Rectangle())
        .pointerStyle(.grabIdle)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { panel.footerHeight = $0 }
    }

    private func refresh() {
        // Closing clears the query; the panel fades out with the results it had, without jumping.
        guard model.isSearching else { return }
        let query = model.searchQuery.trimmingCharacters(in: .whitespaces)
        if query.isEmpty {
            results = model.projects.map(SearchItem.project)
        } else {
            let found = model.searchAll(query)
            results = found.projects.map(SearchItem.project)
                + found.tasks.map(SearchItem.task)
                + found.modules.map(SearchItem.module)
        }
        let words = query.lowercased().split(separator: " ").map(String.init)
        let commands = PaletteCommand.available(in: model)
        let matching = words.isEmpty
            ? commands.filter { $0.id == "new-task" || $0.id == "new-project" }
            : Array(commands.filter { $0.matches(words) }.prefix(8))
        results += matching.map(SearchItem.command)
        results += SettingEntry.matching(query).prefix(5).map(SearchItem.setting)
        // A query that starts like a command ("move", "new", "hide") lists the actions first.
        actionsFirst = !words.isEmpty && matching.contains { command in
            command.title.lowercased().split(separator: " ").first?.hasPrefix(words[0]) == true
        }
        // Keyboard order follows the sections on screen.
        results.sort { order(of: $0.section) < order(of: $1.section) }
        highlighted = results.first?.id
    }

    private func order(of section: SearchItem.Section) -> Int {
        actionsFirst && section == .actions ? -1 : section.rawValue
    }

    private var sections: [SearchItem.Section] {
        SearchItem.Section.allCases.sorted { order(of: $0) < order(of: $1) }
    }

    private func move(by step: Int) -> KeyPress.Result {
        guard !results.isEmpty else { return .handled }
        let index = results.firstIndex { $0.id == highlighted } ?? -1
        highlighted = results[(index + step).clamped(to: 0...(results.count - 1))].id
        return .handled
    }

    private func openHighlighted() {
        guard let item = results.first(where: { $0.id == highlighted }) ?? results.first else { return }
        open(item)
    }

    private func open(_ item: SearchItem) {
        close()
        switch item {
        case .project(let project):
            model.pager.show(project.id, model: model)
        case .task(let task):
            model.open(task)
        case .module(let module):
            model.destination = .project(module.projectId)
            model.showWorkItems(module: module)
        case .command(let command):
            command.run(model)
        case .setting(let entry):
            model.revealedSetting = entry.id
            openSettings()
        }
    }

    private func close() {
        model.isSearching = false
    }
}

enum SearchItem: Identifiable {
    case project(Project)
    case task(TaskItem)
    case module(Module)
    case command(PaletteCommand)
    case setting(SettingEntry)

    enum Section: Int, CaseIterable {
        case projects, tasks, modules, actions, settings

        var title: String {
            switch self {
            case .projects: String(localized: "Projects")
            case .tasks: String(localized: "Work items")
            case .modules: String(localized: "Modules")
            case .actions: String(localized: "Actions")
            case .settings: String(localized: "Settings")
            }
        }
    }

    var id: String {
        switch self {
        case .project(let project): "p-\(project.id)"
        case .task(let task): "t-\(task.id)"
        case .module(let module): "m-\(module.id)"
        case .command(let command): "a-\(command.id)"
        case .setting(let entry): "s-\(entry.id)"
        }
    }

    var section: Section {
        switch self {
        case .project: .projects
        case .task: .tasks
        case .module: .modules
        case .command: .actions
        case .setting: .settings
        }
    }
}

private struct SearchRow: View {
    let model: AppModel
    let item: SearchItem
    let isHighlighted: Bool

    var body: some View {
        HStack(spacing: 10) {
            switch item {
            case .project(let project):
                ProjectTile(icon: project.icon, size: 18)
                Text(project.name)
                Spacer()
                Text(project.key)
                    .font(.caption.weight(.semibold).monospaced())
                    .foregroundStyle(.secondary)
            case .task(let task):
                KindIcon(kind: task.kind)
                Text(model.identifier(of: task))
                    .font(.system(size: 12, weight: .medium).monospacedDigit())
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 64, alignment: .leading)
                Text(task.title)
                    .lineLimit(1)
                    .strikethrough(task.status == .done, color: .secondary)
                Spacer(minLength: 8)
                StatusIcon(status: task.status)
                projectBadge(model.project(of: task))
            case .module(let module):
                Image(systemName: "shippingbox")
                    .foregroundStyle(.secondary)
                    .frame(width: 18)
                Text(module.name)
                Spacer(minLength: 8)
                projectBadge(model.project(withID: module.projectId))
            case .command(let command):
                Image(systemName: command.symbol)
                    .foregroundStyle(.secondary)
                    .frame(width: 18)
                Text(command.title)
                    .lineLimit(1)
                Spacer(minLength: 8)
                if let shortcut = command.shortcut {
                    Text(shortcut)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                }
            case .setting(let entry):
                Image(systemName: entry.pane.symbol)
                    .foregroundStyle(.secondary)
                    .frame(width: 18)
                Text(entry.title)
                    .lineLimit(1)
                Spacer(minLength: 8)
                Text(entry.location)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .fixedSize()
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(isHighlighted ? AnyShapeStyle(.tint.opacity(0.15)) : AnyShapeStyle(.clear))
        )
        .contentShape(Rectangle())
    }

    @ViewBuilder
    private func projectBadge(_ project: Project?) -> some View {
        if let project {
            HStack(spacing: 5) {
                ProjectTile(icon: project.icon, size: 14)
                Text(project.name)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .fixedSize()
        }
    }
}
