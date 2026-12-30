import OpenBoardCore
import SwiftUI

// MARK: Overview

/// How the project is going, in the style chosen beside Edit Project, in Settings › Appearance, or in the
/// View menu.
struct OverviewView: View {
    let model: AppModel
    let project: Project
    @AppStorage(SettingKey.overviewStyle) private var style: OverviewStyle = .standard

    var body: some View {
        if model.tasks.isEmpty && style != .cards {
            ContentUnavailableView {
                Label("Nothing Here Yet", systemImage: "square.grid.3x3")
            } description: {
                Text(project.notes.isEmpty ? String(localized: "Add the first work item, and this page shows how the project is going.") : project.notes)
            } actions: {
                Button("New Work Item") { model.beginNewTask() }
                    .glassButton(prominent: true)
            }
        } else {
            Group {
                switch style {
                case .tiles: OverviewTilesPage(model: model, project: project)
                case .map: OverviewMapPage(model: model, project: project)
                case .story: OverviewStoryPage(model: model, project: project)
                case .cards: OverviewCardsPage(model: model, project: project)
                }
            }
            .finishesTasks(model)
        }
    }
}

struct OverviewStyleMenu: View {
    @AppStorage(SettingKey.overviewStyle) private var style: OverviewStyle = .standard
    @AppStorage(SettingKey.homeShape) private var shape: HomeShape = .rounded

    var body: some View {
        Menu {
            Picker("Overview", selection: $style) {
                ForEach(OverviewStyle.allCases) { Label($0.title, systemImage: $0.symbol).tag($0) }
            }
            .pickerStyle(.inline)
            if style == .map || style == .story {
                Picker("Shapes", selection: $shape) {
                    ForEach(HomeShape.allCases) { Label($0.title, systemImage: $0.symbol).tag($0) }
                }
                .pickerStyle(.inline)
            }
        } label: {
            Image(systemName: style.symbol)
        }
        .glassMenu(circle: true)
        .help("Overview style")
        .accessibilityLabel("Overview style: \(style.title)")
    }
}

private struct OverviewCardsPage: View {
    let model: AppModel
    let project: Project

    private var openTasks: [TaskItem] {
        model.tasks.filter { $0.status != .done }
    }

    private var overdue: [TaskItem] {
        openTasks.filter { $0.dueDate.map(Day.isOverdue) ?? false }
    }

    private var dueSoon: [TaskItem] {
        let horizon = Day.string(daysFromToday: 7)
        return openTasks
            .filter { task in task.dueDate.map { $0 <= horizon } ?? false }
            .sorted { ($0.dueDate ?? "") < ($1.dueDate ?? "") }
    }

    private var recentlyDone: [TaskItem] {
        model.tasks
            .filter { $0.status == .done }
            .sorted { ($0.completedAt ?? 0) > ($1.completedAt ?? 0) }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header
                stats
                statusBreakdown
                HStack(alignment: .top, spacing: 16) {
                    TaskListCard(model: model, title: String(localized: "Due soon"), symbol: "calendar", tasks: Array(dueSoon.prefix(8)),
                                 empty: String(localized: "Nothing due in the next 7 days."))
                    TaskListCard(model: model, title: String(localized: "Recently completed"), symbol: "checkmark.circle",
                                 tasks: Array(recentlyDone.prefix(8)), empty: String(localized: "Nothing finished yet."))
                }
                HStack(alignment: .top, spacing: 16) {
                    labelsCard
                    modulesCard
                }
            }
            .padding(24)
            .frame(maxWidth: 1100, alignment: .leading)
        }
    }

    private var header: some View {
        HStack(alignment: .top, spacing: 14) {
            ProjectTile(icon: project.icon, size: 48)
            VStack(alignment: .leading, spacing: 4) {
                Text(project.name).font(.title2.weight(.semibold))
                Text(project.notes.isEmpty ? String(localized: "No description yet.") : project.notes)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private var stats: some View {
        HStack(spacing: 12) {
            StatTile(title: String(localized: "Open (count)", defaultValue: "Open"), value: openTasks.count, symbol: "circle", tint: .secondary)
            StatTile(title: String(localized: "In progress"), value: model.tasks.filter { $0.status == .doing }.count,
                     symbol: "circle.lefthalf.filled", tint: .orange)
            StatTile(title: String(localized: "Overdue"), value: overdue.count, symbol: "exclamationmark.circle", tint: .red)
            StatTile(title: String(localized: "Done"), value: model.tasks.count - openTasks.count, symbol: "checkmark.circle.fill", tint: .green)
        }
    }

    private var statusBreakdown: some View {
        Card(title: String(localized: "Progress"), symbol: "chart.bar") {
            let total = max(model.tasks.count, 1)
            let statuses: [TaskStatus] = [.done, .doing, .todo, .backlog]
            VStack(alignment: .leading, spacing: 10) {
                GeometryReader { geometry in
                    HStack(spacing: 2) {
                        ForEach(statuses, id: \.self) { status in
                            let count = model.tasks.filter { $0.status == status }.count
                            if count > 0 {
                                Rectangle()
                                    .fill(status.barColor.gradient)
                                    .frame(width: geometry.size.width * CGFloat(count) / CGFloat(total))
                            }
                        }
                    }
                    .clipShape(Capsule())
                }
                .frame(height: 10)
                HStack(spacing: 16) {
                    ForEach(statuses, id: \.self) { status in
                        HStack(spacing: 6) {
                            Circle().fill(status.barColor).frame(width: 8, height: 8)
                            Text("\(status.title) \(model.tasks.filter { $0.status == status }.count)")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    Text("\(TaskProgress(model.tasks).percent) done")
                        .font(.caption.weight(.semibold))
                }
            }
        }
    }

    private var labelsCard: some View {
        Card(title: String(localized: "Labels"), symbol: "tag") {
            if model.labels.isEmpty {
                EmptyLine(text: String(localized: "No labels yet."), action: String(localized: "Add Labels…")) { model.projectBeingEdited = project }
            } else {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(model.labels, id: \.id) { label in
                        let progress = TaskProgress(model.tasks(withLabel: label))
                        Button {
                            model.showWorkItems(label: label)
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Circle().fill(Palette.color(label.color)).frame(width: 8, height: 8)
                                    Text(label.name).font(.callout.weight(.medium))
                                    Spacer()
                                    Text("\(progress.done)/\(progress.total)").font(.caption).foregroundStyle(.secondary)
                                }
                                ProgressBar(fraction: progress.fraction)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
    }

    private var modulesCard: some View {
        Card(title: String(localized: "Modules"), symbol: "shippingbox") {
            if model.modules.isEmpty {
                EmptyLine(text: String(localized: "No modules yet."), action: String(localized: "New Module…")) { model.isCreatingModule = true }
            } else {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(model.modules, id: \.id) { module in
                        let progress = TaskProgress(model.tasks(inModule: module))
                        Button {
                            model.showWorkItems(module: module)
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Text(module.name).font(.callout.weight(.medium))
                                    Spacer()
                                    Text("\(progress.done)/\(progress.total)").font(.caption).foregroundStyle(.secondary)
                                }
                                ProgressBar(fraction: progress.fraction)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
    }
}

private extension TaskStatus {
    var barColor: Color {
        switch self {
        case .backlog: .gray.opacity(0.5)
        case .todo: .gray
        case .doing: .orange
        case .done: .green
        }
    }
}

private struct StatTile: View {
    let title: String
    let value: Int
    let symbol: String
    let tint: Color

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Label(title, systemImage: symbol)
                .font(.caption.weight(.medium))
                .foregroundStyle(tint)
            Text("\(value)")
                .font(.system(size: 26, weight: .semibold).monospacedDigit())
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(14)
        .liquidGlass(in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}

/// A titled section on Liquid Glass (Overview and Home), like the Modules and Labels cards.
struct Card<Content: View>: View {
    let title: String
    let symbol: String
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(title, systemImage: symbol)
                .font(.headline)
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(16)
        .liquidGlass(in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}

private struct EmptyLine: View {
    let text: String
    let action: String
    let perform: () -> Void

    var body: some View {
        HStack {
            Text(text).foregroundStyle(.secondary)
            Spacer()
            Button(action, action: perform)
                .glassButton()
                .controlSize(.small)
        }
    }
}

struct TaskListCard: View {
    let model: AppModel
    let title: String
    let symbol: String
    let tasks: [TaskItem]
    let empty: String
    var showsProject = false
    var isCompact = true

    var body: some View {
        Card(title: title, symbol: symbol) {
            if tasks.isEmpty {
                Text(empty).foregroundStyle(.secondary)
            } else {
                VStack(spacing: 2) {
                    ForEach(tasks, id: \.id) { task in
                        Button {
                            model.open(task)
                        } label: {
                            WorkItemRow(model: model, task: task, showsProject: showsProject, isCompact: isCompact)
                                .padding(.horizontal, 6)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(RowButtonStyle())
                    }
                }
            }
        }
    }
}

struct RowButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(configuration.isPressed ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear))
            )
    }
}

// MARK: Labels

/// Every label of the project with how many of its work items are done, like the modules.
struct LabelsView: View {
    let model: AppModel

    var body: some View {
        VStack(spacing: 0) {
            if model.labels.isEmpty {
                ContentUnavailableView {
                    Label("No Labels Yet", systemImage: "tag")
                } description: {
                    Text("Labels sort work across modules, like Bug, Design, or Docs.")
                } actions: {
                    Button("Add Labels") { model.projectBeingEdited = model.selectedProject }
                        .glassButton(prominent: true)
                }
            } else {
                ScrollView {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 260, maximum: 380), spacing: 16)], spacing: 16) {
                        ForEach(model.labels, id: \.id) { label in
                            LabelCard(model: model, label: label)
                        }
                    }
                    .padding(24)
                }
            }
        }
    }
}

private struct LabelCard: View {
    let model: AppModel
    let label: TaskLabel

    var body: some View {
        let tasks = model.tasks(withLabel: label)
        let progress = TaskProgress(tasks)
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Circle().fill(Palette.color(label.color)).frame(width: 10, height: 10)
                Text(label.name).font(.headline).lineLimit(1)
                Spacer()
                Text("\(tasks.count) \(tasks.count == 1 ? "item" : "items")")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            ProgressBar(fraction: progress.fraction)
            HStack {
                Text("\(progress.done) of \(progress.total) done")
                Spacer()
                Text(progress.percent).fontWeight(.semibold)
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            Button("View on Board") { model.showWorkItems(label: label) }
                .glassButton()
                .controlSize(.small)
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .padding(16)
        .liquidGlass(in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}

// MARK: Modules

struct ModulesView: View {
    let model: AppModel

    var body: some View {
        VStack(spacing: 0) {
            if model.modules.isEmpty {
                ContentUnavailableView {
                    Label("No Modules Yet", systemImage: "shippingbox")
                } description: {
                    Text("A module groups related work, like an epic or a feature, so you can see how far it is.")
                } actions: {
                    Button("New Module") { model.isCreatingModule = true }
                        .glassButton(prominent: true)
                }
            } else {
                ScrollView {
                    let active = model.modules.filter { !$0.archived }
                    let archived = model.modules.filter(\.archived)
                    VStack(alignment: .leading, spacing: 24) {
                        if !active.isEmpty {
                            moduleGrid(active)
                        }
                        if !archived.isEmpty {
                            DisclosureGroup("Archived") {
                                moduleGrid(archived)
                                    .padding(.top, 12)
                            }
                        }
                    }
                    .padding(24)
                }
            }
        }
    }

    private func moduleGrid(_ modules: [Module]) -> some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 300, maximum: 420), spacing: 16)], spacing: 16) {
            ForEach(modules, id: \.id) { module in
                ModuleCard(model: model, module: module)
            }
        }
    }
}

private struct ModuleCard: View {
    let model: AppModel
    let module: Module

    var body: some View {
        let tasks = model.tasks(inModule: module)
        let progress = TaskProgress(tasks)
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Image(systemName: "shippingbox.fill").foregroundStyle(.tint)
                Text(module.name).font(.headline).lineLimit(1)
                Spacer()
                Menu {
                    menuActions
                } label: {
                    Image(systemName: "ellipsis")
                }
                .glassMenu(circle: true)
                .controlSize(.small)
            }
            Text(module.description.isEmpty ? String(localized: "No description.") : module.description)
                .font(.callout)
                .foregroundStyle(.secondary)
                .lineLimit(2, reservesSpace: true)
            ProgressBar(fraction: progress.fraction)
            HStack {
                Text("\(progress.done) of \(progress.total) done")
                Spacer()
                Text(progress.percent).fontWeight(.semibold)
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            Button("View on Board") { model.showWorkItems(module: module) }
                .glassButton()
                .controlSize(.small)
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .padding(16)
        .liquidGlass(in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .focusable()
        .focusedValue(\.moduleArchiveTarget, module)
        .contextMenu {
            if !module.archived {
                PinMenuItem(model: model, kind: .module, itemID: module.id, projectID: module.projectId)
            }
            menuActions
        }
    }

    private var menuActions: some View {
        Group {
            Button("Edit…") { model.moduleBeingEdited = module }
            Button(module.archived ? "Unarchive" : "Archive") {
                model.setModuleArchived(module, archived: !module.archived)
            }
            Button("Delete", role: .destructive) { model.deleteModule(module) }
        }
    }
}

struct ModuleEditor: View {
    let model: AppModel
    @ViewState var module: Module
    let isNew: Bool
    @Environment(\.dismiss) private var dismiss

    init(model: AppModel, module: Module, isNew: Bool) {
        self.model = model
        _module = State(initialValue: module)
        self.isNew = isNew
    }

    static func blank(for project: Project) -> Module {
        Module(id: "", projectId: project.id, name: "", description: "", sortOrder: 0, archived: false)
    }

    var body: some View {
        VStack(spacing: 0) {
            Form {
                TextField("Name", text: $module.name, prompt: Text("Onboarding"))
                TextField("Description", text: $module.description, prompt: Text("What this module delivers"),
                          axis: .vertical)
                    .lineLimit(3...6)
            }
            .formStyle(.grouped)
            SheetButtons(isNew: isNew, canSave: !module.name.trimmingCharacters(in: .whitespaces).isEmpty) {
                if model.saveModule(module, isNew: isNew) { dismiss() }
            }
        }
        .frame(width: 420)
        .fixedSize(horizontal: false, vertical: true)
    }
}

struct SheetButtons: View {
    let isNew: Bool
    let canSave: Bool
    let save: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HStack {
            Spacer()
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
                .glassButton()
            Button(isNew ? "Create" : "Save", action: save)
                .keyboardShortcut(.defaultAction)
                .glassButton(prominent: true)
                .disabled(!canSave)
        }
        .padding(16)
    }
}
