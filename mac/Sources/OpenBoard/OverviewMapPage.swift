import OpenBoardCore
import SwiftUI

/// A row of the map: a module, the items without one, or a kind of work in a project that has no modules.
enum MapRow: Hashable {
    case module(String), noModule, kind(TaskKind)

    /// The rows a project needs.
    static func rows(modules: [Module], tasks: [TaskItem]) -> [MapRow] {
        let shown = modules.filter { !$0.archived }
        guard !shown.isEmpty else { return TaskKind.all.filter { kind in tasks.contains { $0.kind == kind } }.map(MapRow.kind) }
        let ids = Set(shown.map(\.id))
        return shown.map { .module($0.id) } + (tasks.contains { !ids.contains($0.moduleId ?? "") } ? [.noModule] : [])
    }

    func holds(_ task: TaskItem, modules: [Module]) -> Bool {
        switch self {
        case .module(let id): task.moduleId == id
        case .noModule: !modules.contains { $0.id == task.moduleId && !$0.archived }
        case .kind(let kind): task.kind == kind
        }
    }
}

/// Overview as a map: modules down, progress across. Work items can be dragged to another place on it, which
/// changes their status and module. Without modules, the rows are the kinds of work.
struct OverviewMapPage: View {
    let model: AppModel
    let project: Project
    @Environment(\.self) private var environment
    private let stored = StoredTileLook()
    @AppStorage(SettingKey.homeShape) private var shape: HomeShape = .rounded
    @ViewState private var size = CGSize(width: 1000, height: 700)
    @ViewState private var target: Place?
    @ViewState private var opened: Set<Place> = []

    private struct Place: Hashable {
        let row: MapRow
        let status: TaskStatus
    }

    private static let statuses: [TaskStatus] = [.done, .doing, .todo, .backlog]
    private static let shown = 5
    private var isRounded: Bool { shape == .rounded }
    private var gutter: CGFloat { size.width < 760 ? 22 : 36 }
    private var nameWidth: CGFloat { size.width < 900 ? 150 : 206 }
    private var cellWidth: CGFloat { max(150, (max(size.width, 0) - nameWidth - gutter - (isRounded ? 14 + 4 * 6 : 0)) / 4) }

    private var rows: [MapRow] { MapRow.rows(modules: model.modules, tasks: model.tasks) }

    private var hasModules: Bool { model.modules.contains { !$0.archived } }

    var body: some View {
        let report = ProjectReport(model.tasks)
        let tones = TileTones(project: project, modules: model.modules, look: stored.look, in: environment)
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .firstTextBaseline, spacing: 20) {
                    Text("Where everything is").font(.system(size: 30, weight: .semibold)).tracking(-0.4)
                    Spacer(minLength: 0)
                    Text(short(report)).font(.system(size: 14)).foregroundStyle(.secondary)
                }
                .padding(.horizontal, gutter)
                .padding(.top, 32)
                .padding(.bottom, 22)
                ScrollView(.horizontal) {
                    VStack(alignment: .leading, spacing: isRounded ? 6 : 0) {
                        HStack(spacing: isRounded ? 6 : 0) {
                            Color.clear.frame(width: nameWidth + gutter, height: 1)
                            ForEach(Self.statuses, id: \.self) { status in
                                HStack(spacing: 7) {
                                    StatusIcon(status: status).font(.system(size: 12))
                                    Text(status.title)
                                    Text("\(report.count(status))").foregroundStyle(.secondary)
                                }
                                .font(.system(size: 13, weight: .medium))
                                .padding(.horizontal, 14)
                                .frame(width: cellWidth, alignment: .leading)
                            }
                        }
                        .padding(.bottom, 6)
                        ForEach(rows, id: \.self) { item in
                            row(item, report: report, tones: tones)
                        }
                    }
                    .padding(.trailing, isRounded ? 14 : 0)
                }
                .scrollIndicators(.never)
                .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
                if !hasModules {
                    HStack(spacing: 14) {
                        Text("With modules, like Launch or Blog, every part of the project gets its own row.").foregroundStyle(.secondary)
                        Button("New Module…") { model.isCreatingModule = true }.glassButton().controlSize(.small)
                    }
                    .font(.system(size: 14))
                    .padding(.horizontal, gutter)
                    .padding(.vertical, 26)
                }
            }
            .frame(minHeight: size.height, alignment: .topLeading)
        }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
    }

    private func short(_ report: ProjectReport) -> String {
        let done = String(localized: "\(report.count(.done)) of \(report.tasks.count) done")
        return report.late.isEmpty ? done : done + ", " + String(localized: "\(report.late.count) late")
    }

    private func row(_ row: MapRow, report: ProjectReport, tones: TileTones) -> some View {
        let tasks = report.tasks.filter { row.holds($0, modules: model.modules) }
        let module: Module? = if case .module(let id) = row { model.modules.first { $0.id == id } } else { nil }
        let color = switch row {
        case .module(let id): tones.color(ofModule: id)
        case .noModule: tones.color(ofModule: nil)
        case .kind(let kind): tones.color(of: kind)
        }
        // Rows share the page's height, so a small project fills it.
        let height = min(260, max(92, (size.height - (hasModules ? 150 : 220)) / CGFloat(max(1, rows.count)) - 6))
        return HStack(alignment: .top, spacing: isRounded ? 6 : 0) {
            Button {
                if let module { model.showWorkItems(module: module) }
            } label: {
                VStack(alignment: .leading, spacing: 5) {
                    Text(name(of: row)).font(.system(size: 16, weight: .semibold)).lineLimit(2)
                    if let module, !module.description.isEmpty {
                        Text(module.description).font(.system(size: 12.5)).foregroundStyle(.secondary).lineLimit(4)
                    }
                }
                .multilineTextAlignment(.leading)
                .padding(.leading, gutter)
                .padding(.trailing, 14)
                .padding(.vertical, 15)
                .frame(width: nameWidth + gutter, alignment: .topLeading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .focusEffectDisabled()
            .allowsHitTesting(module != nil)
            ForEach(Self.statuses, id: \.self) { status in
                cell(Place(row: row, status: status), tasks.filter { $0.status == status }, color: color)
            }
        }
        .frame(minHeight: height, alignment: .top)
        .fixedSize(horizontal: false, vertical: true)
        .overlay(alignment: .top) {
            if !isRounded { Rectangle().fill(.separator).frame(height: 1).opacity(0.7) }
        }
    }

    private func name(of row: MapRow) -> String {
        switch row {
        case .module(let id): model.modules.first { $0.id == id }?.name ?? ""
        case .noModule: String(localized: "No module")
        case .kind(let kind): kind.title
        }
    }

    /// Color is where the work is, stronger the further it got. Places without any stay faint.
    private func strength(_ status: TaskStatus) -> Double {
        switch status {
        case .done: 0.36
        case .doing: 0.23
        case .todo: 0.14
        case .backlog: 0.09
        }
    }

    private func cell(_ place: Place, _ tasks: [TaskItem], color: Color) -> some View {
        let isOpen = opened.contains(place) || tasks.count <= Self.shown + 1
        let shape = RoundedRectangle(cornerRadius: isRounded ? 12 : 0, style: .continuous)
        return VStack(alignment: .leading, spacing: 4) {
            ForEach(isOpen ? tasks : Array(tasks.prefix(Self.shown)), id: \.id) { task in
                MapItem(model: model, task: task)
            }
            if !isOpen {
                Button("\(tasks.count - Self.shown) more") { _ = withAnimation(.snappy(duration: 0.25)) { opened.insert(place) } }
                    .buttonStyle(.plain)
                    .font(.system(size: 12.5))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 3)
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 11)
        .frame(width: cellWidth, alignment: .topLeading)
        .frame(maxHeight: .infinity, alignment: .top)
        .background { shape.fill(color.opacity((tasks.isEmpty ? 0.05 : strength(place.status)) + (target == place ? 0.18 : 0))) }
        .overlay { if target == place { shape.strokeBorder(color, lineWidth: 2) } }
        .contentShape(Rectangle())
        .dropDestination(for: HomeDrag.self) { items, _ in
            items.first.map { move($0.id, to: place) } ?? false
        } isTargeted: { inside in
            if inside { target = place } else if target == place { target = nil }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(name(of: place.row)), \(place.status.title)")
    }

    private func move(_ id: String, to place: Place) -> Bool {
        guard let task = model.tasks.first(where: { $0.id == id }) else { return false }
        withAnimation(.snappy(duration: 0.28)) { model.place(task, in: place.row, status: place.status) }
        return true
    }
}

extension AppModel {
    /// Puts a work item on another place of the map. An item that is already in a lane of that status stays in it.
    func place(_ task: TaskItem, in row: MapRow, status: TaskStatus) {
        var edited = task
        switch row {
        case .module(let id): edited.moduleId = id
        case .noModule: if !row.holds(task, modules: modules) { edited.moduleId = nil }
        case .kind(let kind): edited.kind = kind
        }
        if edited != task { save(edited, from: task) }
        if task.status != status { setStatus(status, of: task) }
    }
}

private struct MapItem: View {
    let model: AppModel
    let task: TaskItem
    @ViewState private var isHovered = false

    var body: some View {
        let isLate = TileFilter.late.matches(task)
        Button {
            model.openBeside(task)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(task.title)
                    .font(.system(size: 13.5))
                    .strikethrough(task.status == .done)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                    .foregroundStyle(task.status == .backlog || task.status == .done ? .secondary : .primary)
                if isLate { Image(systemName: "exclamationmark.circle.fill").font(.system(size: 11)).foregroundStyle(.red).help("Late \(HomeAgenda.dueNote(task) ?? "")") }
                if let note = HomeAgenda.agentNote(task) { Image(systemName: "sparkles").font(.system(size: 11)).help(note) }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 7)
            .padding(.vertical, 4)
            .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(Color.primary.opacity(isHovered ? 0.09 : 0)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .onHover { isHovered = $0 }
        .contextMenu { HomeTaskMenu(model: model, task: task) }
        .draggable(HomeDrag(id: task.id)) {
            Text(task.title).font(.system(size: 13, weight: .medium)).lineLimit(1).padding(.horizontal, 12).padding(.vertical, 8)
        }
    }
}
