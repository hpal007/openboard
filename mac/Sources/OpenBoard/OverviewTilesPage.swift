import OpenBoardCore
import SwiftUI

/// A project's work items in the order they get done, and one sentence on how it is going.
struct ProjectReport {
    let tasks: [TaskItem]
    let late: [TaskItem]

    init(_ tasks: [TaskItem], day: String = Day.today) {
        let order: [TaskStatus] = [.done, .doing, .todo, .backlog]
        self.tasks = tasks.sorted { a, b in
            let first = order.firstIndex(of: a.status) ?? 0, second = order.firstIndex(of: b.status) ?? 0
            if first != second { return first < second }
            if a.status == .done { return (a.completedAt ?? 0, a.number) < (b.completedAt ?? 0, b.number) }
            return (a.sortOrder, a.number) < (b.sortOrder, b.number)
        }
        late = self.tasks.filter { $0.status != .done && ($0.dueDate.map { $0 < day } ?? false) }
    }

    func count(_ status: TaskStatus) -> Int { tasks.filter { $0.status == status }.count }

    var summary: String {
        let done = count(.done), total = tasks.count
        let start = switch done {
        case 0: total == 1 ? String(localized: "One thing to do, not done yet.") : String(localized: "\(Self.capital(total)) things to do, none of them done yet.")
        case total: total == 1 ? String(localized: "The one thing here is done.") : String(localized: "All \(HomeAgenda.count(total)) things are done.")
        default: done == 1 ? String(localized: "One of \(HomeAgenda.count(total)) things is done.")
            : String(localized: "\(Self.capital(done)) of \(HomeAgenda.count(total)) things are done.")
        }
        var rest: [String] = []
        if !late.isEmpty { rest.append(late.count == 1 ? String(localized: "one is late") : String(localized: "\(HomeAgenda.count(late.count)) are late")) }
        let held = tasks.filter { $0.agentSession == .working }
        if let task = held.first {
            rest.append(held.count == 1 ? String(localized: "\(HomeAgenda.name(ofAgentOn: task)) is working on “\(task.title)”") : String(localized: "agents are working on \(HomeAgenda.count(held.count))"))
        }
        guard let first = rest.first else { return start }
        return start + " " + first.prefix(1).uppercased() + first.dropFirst() + (rest.count > 1 ? String(localized: ", and ") + rest[1] : "") + "."
    }

    private static func capital(_ count: Int) -> String {
        let word = HomeAgenda.count(count)
        return word.prefix(1).uppercased() + word.dropFirst()
    }
}

/// Overview as a quilt: every work item is a tile that gains color as it gets done.
struct OverviewTilesPage: View {
    let model: AppModel
    let project: Project
    @Environment(\.self) private var environment
    private let stored = StoredTileLook()
    @AppStorage(SettingKey.accent) private var accentChoice: AccentChoice = .blue
    @ViewState private var width: CGFloat = 900
    @ViewState private var height: CGFloat = 700
    /// The part of the legend under the pointer: only its tiles keep their color.
    @ViewState private var highlighted: TileFilter?

    private var isNarrow: Bool { width < 680 }

    var body: some View {
        let report = ProjectReport(model.tasks)
        let tones = TileTones(project: project, modules: model.modules, look: stored.look, in: environment)
        let turns = model.tileTurns(for: project)
        let padding: CGFloat = isNarrow ? 24 : 48
        ScrollView {
            VStack(alignment: .leading, spacing: 30) {
                OverviewTitle(project: project, summary: report.summary, isNarrow: isNarrow)
                VStack(alignment: .leading, spacing: 16) {
                    TileQuilt(model: model, tasks: report.tasks, turns: turns, tones: tones, width: min(width, 1160) - padding * 2, highlighted: highlighted)
                    TileLegend(project: project, modules: model.modules, report: report, tones: tones, highlighted: $highlighted)
                }
                OverviewDetails(model: model, project: project, report: report, tones: tones, highlighted: $highlighted, isNarrow: width < 820)
            }
            .padding(.horizontal, padding)
            .padding(.top, isNarrow ? 26 : 38)
            .padding(.bottom, 32)
            .frame(maxWidth: 1160, minHeight: height, alignment: .topLeading)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { (width, height) = ($0.width, $0.height) }
    }
}

struct OverviewTitle: View {
    let project: Project
    let summary: String
    let isNarrow: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(project.name)
                .font(.system(size: isNarrow ? 30 : 42, weight: .bold))
                .tracking(isNarrow ? -0.4 : -1)
                .lineLimit(2)
            if !project.notes.isEmpty {
                Text(project.notes).font(.system(size: 15.5)).lineLimit(3).frame(maxWidth: 640, alignment: .leading)
            }
            Text(summary)
                .font(.system(size: 15.5))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: 640, alignment: .leading)
        }
    }
}

/// What a part of the legend, or a module or label, stands for.
enum TileFilter: Equatable {
    case status(TaskStatus), late, kind(TaskKind), module(String), label(String)

    func matches(_ task: TaskItem) -> Bool {
        switch self {
        case .status(let status): task.status == status
        case .late: task.status != .done && (task.dueDate.map(Day.isOverdue) ?? false)
        case .kind(let kind): task.kind == kind
        case .module(let id): task.moduleId == id
        case .label(let id): task.labelIds.contains(id)
        }
    }
}

/// The tiles, drawn in one canvas so a project with hundreds of items stays quick. Pointing at one names it,
/// and a click opens it.
private struct TileQuilt: View {
    let model: AppModel
    let tasks: [TaskItem]
    let turns: TileTurns
    let tones: TileTones
    let width: CGFloat
    let highlighted: TileFilter?
    @ViewState private var hovered: Int?
    @ViewState private var labelWidth: CGFloat = 0
    @Environment(\.layoutDirection) private var direction

    private static let margin: CGFloat = 12

    var body: some View {
        let grid = TileGrid(count: tasks.count, width: width)
        Canvas { context, _ in
            var context = context
            context.translateBy(x: Self.margin, y: Self.margin)
            for (index, task) in tasks.enumerated() where index != hovered {
                TileArt.draw(task, turn: turns.turn(of: task), tone: tones.tone(of: task), look: tones.look, in: grid.rect(index), context: context,
                             dimmed: highlighted.map { !$0.matches(task) } ?? false)
            }
            // The one under the pointer last, a little larger, over its neighbors.
            if let hovered, tasks.indices.contains(hovered) {
                let lift = min(5, grid.side * 0.1)
                var raised = context
                raised.addFilter(.shadow(color: .black.opacity(0.35), radius: 7, y: 3))
                let rect = grid.rect(hovered).insetBy(dx: -lift, dy: -lift)
                raised.fill(Path(roundedRect: rect, cornerRadius: min(12, rect.width * 0.16), style: .continuous),
                            with: .color(Color(nsColor: .windowBackgroundColor)))
                TileArt.draw(tasks[hovered], turn: turns.turn(of: tasks[hovered]), tone: tones.tone(of: tasks[hovered]), look: tones.look,
                             in: rect, context: context)
            }
        }
        // Room around the edge for the raised tile and its shadow.
        .padding(-Self.margin)
        .frame(width: max(40, width), height: grid.height)
        .contentShape(Rectangle())
        .onContinuousHover { phase in
            let index: Int? = if case .active(let point) = phase { grid.index(at: point) } else { nil }
            if index != hovered { hovered = index }
        }
        .onTapGesture { point in
            if let index = grid.index(at: point) { model.openBeside(tasks[index]) }
        }
        .contextMenu {
            if let hovered, tasks.indices.contains(hovered) { HomeTaskMenu(model: model, task: tasks[hovered]) }
        }
        .overlay(alignment: .topLeading) {
            if let hovered, tasks.indices.contains(hovered) {
                let rect = grid.rect(hovered)
                TileLabel(model: model, task: tasks[hovered])
                    .environment(\.layoutDirection, direction)
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { labelWidth = $0 }
                    .offset(x: min(max(0, rect.midX - labelWidth / 2), max(0, width - labelWidth)), y: rect.maxY + 12)
                    .allowsHitTesting(false)
            }
        }
        // The canvas draws from the left in every language, so the label does too.
        .environment(\.layoutDirection, .leftToRight)
        .zIndex(1)
        .accessibilityChildren {
            // A control for each of hundreds of tiles makes the page slow to open; the board lists them as well.
            ForEach(tasks.count <= 80 ? tasks : [], id: \.id) { task in
                Button("\(task.title), \(task.status.title)") { model.openBeside(task) }
            }
        }
        .accessibilityLabel("All work items")
        .accessibilityValue(ProjectReport(tasks).summary)
    }
}

/// The name of the tile under the pointer.
private struct TileLabel: View {
    let model: AppModel
    let task: TaskItem

    var body: some View {
        let isLate = TileFilter.late.matches(task)
        let more = [model.module(of: task)?.name, HomeAgenda.agentNote(task), task.status == .done ? String(localized: "done")
            : HomeAgenda.dueNote(task).map { isLate ? String(localized: "late \($0)") : String(localized: "due \($0)") }]
            .compactMap(\.self).joined(separator: ", ")
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 7) {
                Image(systemName: task.kind.symbol).font(.system(size: 11, weight: .semibold)).foregroundStyle(task.kind.color)
                Text(model.identifier(of: task)).foregroundStyle(.secondary)
                Text(task.title).fontWeight(.semibold).lineLimit(1)
            }
            .font(.system(size: 13))
            if !more.isEmpty { Text(more).font(.system(size: 12)).foregroundStyle(isLate ? .red : .secondary) }
        }
        .fixedSize()
        .padding(.horizontal, 13)
        .padding(.vertical, 9)
        .background(Color(nsColor: .windowBackgroundColor), in: RoundedRectangle(cornerRadius: 11, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 11, style: .continuous).strokeBorder(.separator))
        .shadow(color: .black.opacity(0.22), radius: 12, y: 5)
    }
}

/// What the tiles mean, and the way to change them. Pointing at a part picks out its tiles.
private struct TileLegend: View {
    let project: Project
    let modules: [Module]
    let report: ProjectReport
    let tones: TileTones
    @Binding var highlighted: TileFilter?
    @ViewState private var isEditing = false

    var body: some View {
        let kinds = TaskKind.all.filter { kind in report.tasks.contains { $0.kind == kind } }
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                FlowLayout(spacing: 6) {
                    ForEach(kinds, id: \.self) { kind in
                        part(.kind(kind)) {
                            TileSwatch(kind: kind, status: .done, tone: tones.sample(kind), look: tones.look, side: 20)
                            Text(verbatim: counted(kind, report.tasks.count { $0.kind == kind }))
                        }
                    }
                }
                FlowLayout(spacing: 6) {
                    ForEach([TaskStatus.done, .doing, .todo, .backlog], id: \.self) { status in
                        if report.count(status) > 0 {
                            part(.status(status)) {
                                TileLevel(status: status, color: kinds.count == 1 ? tones.color(of: kinds[0]) : .secondary)
                                Text("\(report.count(status)) \(words(status))").foregroundStyle(.secondary)
                            }
                        }
                    }
                    if !report.late.isEmpty {
                        part(.late) {
                            Image(systemName: "exclamationmark.circle.fill").font(.system(size: 14)).foregroundStyle(.red)
                            Text("\(report.late.count) late").foregroundStyle(.red)
                        }
                    }
                }
            }
            .padding(.leading, -8)
            Spacer(minLength: 0)
            Button {
                isEditing = true
            } label: {
                Label("Customize", systemImage: "paintpalette")
            }
            .glassButton()
            .controlSize(.small)
            .help("Pictures, shapes, and colors of the tiles")
            .appKitPopover(isPresented: $isEditing, arrowEdge: .bottom) { TileLookEditor(project: project, modules: modules) }
        }
        .font(.system(size: 13))
    }

    private func counted(_ kind: TaskKind, _ count: Int) -> String {
        if count == 1 { return "1 \(kind.title.insideSentence)" }
        return switch kind {
        case .task: String(localized: "\(count) tasks")
        case .feature: String(localized: "\(count) features")
        case .improvement: String(localized: "\(count) improvements")
        case .bug: String(localized: "\(count) bugs")
        }
    }

    private func words(_ status: TaskStatus) -> String {
        switch status {
        case .done: String(localized: "done")
        case .doing: String(localized: "in progress")
        case .todo: String(localized: "to do")
        case .backlog: String(localized: "in the backlog")
        }
    }

    private func part(_ filter: TileFilter, @ViewBuilder content: () -> some View) -> some View {
        HStack(spacing: 7, content: content)
            .lineLimit(1)
            .padding(.horizontal, 8)
            .frame(height: 28)
            .background(Capsule().fill(.quaternary.opacity(highlighted == filter ? 0.8 : 0)))
            .contentShape(Capsule())
            .onHover { inside in
                if inside { highlighted = filter } else if highlighted == filter { highlighted = nil }
            }
    }
}

/// How full a tile is at each step, without its picture.
private struct TileLevel: View {
    let status: TaskStatus
    let color: Color

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 4, style: .continuous)
        ZStack(alignment: .bottom) {
            switch status {
            case .done: shape.fill(color)
            case .doing:
                shape.fill(color.opacity(0.25))
                Rectangle().fill(color.opacity(0.75)).frame(height: 7)
            case .todo: shape.strokeBorder(color, lineWidth: 1.5)
            case .backlog: shape.strokeBorder(color.opacity(0.8), style: StrokeStyle(lineWidth: 1.2, dash: [2.5, 2]))
            }
        }
        .frame(width: 14, height: 14)
        .clipShape(shape)
        .accessibilityHidden(true)
    }
}

/// What comes up and what was finished, beside the modules and labels.
struct OverviewDetails: View {
    let model: AppModel
    let project: Project
    let report: ProjectReport
    let tones: TileTones
    @Binding var highlighted: TileFilter?
    let isNarrow: Bool
    var showsWork = true
    @AppStorage(SettingKey.accent) private var accentChoice: AccentChoice = .blue

    var body: some View {
        if !showsWork {
            VStack(alignment: .leading, spacing: 28) { modules; labels }
        } else if isNarrow {
            VStack(alignment: .leading, spacing: 30) { upcoming; finished; modules; labels }
        } else {
            HStack(alignment: .top, spacing: 64) {
                VStack(alignment: .leading, spacing: 30) { upcoming; finished }
                    .frame(maxWidth: .infinity, alignment: .leading)
                VStack(alignment: .leading, spacing: 30) { modules; labels }
                    .frame(width: 300, alignment: .leading)
            }
        }
    }

    private func heading(_ title: String) -> some View {
        Text(title).font(.system(size: 16, weight: .semibold)).padding(.bottom, 6)
    }

    @ViewBuilder
    private var upcoming: some View {
        let queue = HomeAgenda(tasks: model.tasks, projectIDs: [project.id]).queue
        if !queue.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                heading(String(localized: "Coming up"))
                HomeList(tasks: queue, limit: 5) { task in
                    let isLate = TileFilter.late.matches(task), agent = HomeAgenda.agentNote(task)
                    HomeRow(model: model, task: task, circle: isLate ? .red : task.status == .doing ? .orange : .secondary,
                            note: agent ?? HomeAgenda.dueNote(task), noteColor: agent != nil ? accentChoice.color ?? .accentColor : isLate ? .red : .secondary,
                            showsProject: false)
                }
            }
        }
    }

    @ViewBuilder
    private var finished: some View {
        let done = report.tasks.filter { $0.status == .done }.sorted { ($0.completedAt ?? 0) > ($1.completedAt ?? 0) }
        if !done.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                heading(String(localized: "Finished lately"))
                HomeList(tasks: done, limit: 3) { task in
                    Button {
                        model.openBeside(task)
                    } label: {
                        HStack(spacing: 12) {
                            Image(systemName: "checkmark.circle.fill").font(.system(size: 16)).foregroundStyle(tones.color(of: task))
                            Text(task.title).font(.system(size: 15)).strikethrough().lineLimit(1)
                            Spacer(minLength: 8)
                            if let at = task.completedAt {
                                Text(Day.label(for: Day.string(from: Date(timeIntervalSince1970: Double(at) / 1000))))
                                    .font(.system(size: 13))
                            }
                        }
                        .foregroundStyle(.secondary)
                        .frame(minHeight: 36)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .focusEffectDisabled()
                    .contextMenu { HomeTaskMenu(model: model, task: task) }
                }
            }
        }
    }

    private var modules: some View {
        VStack(alignment: .leading, spacing: 4) {
            heading(String(localized: "Modules"))
            if model.modules.filter({ !$0.archived }).isEmpty {
                empty(String(localized: "Group the work into parts, like Launch or Blog."), String(localized: "New Module…")) { model.isCreatingModule = true }
            }
            ForEach(model.modules.filter { !$0.archived }, id: \.id) { module in
                let tasks = report.tasks.filter { $0.moduleId == module.id }
                let done = tasks.filter { $0.status == .done }.count
                Button {
                    model.showWorkItems(module: module)
                } label: {
                    VStack(alignment: .leading, spacing: 7) {
                        HStack {
                            Text(module.name).lineLimit(1)
                            Spacer(minLength: 8)
                            Text(tasks.isEmpty ? String(localized: "empty") : String(localized: "\(done) of \(tasks.count)")).font(.system(size: 13)).foregroundStyle(.secondary)
                        }
                        .font(.system(size: 14.5))
                        ModuleBar(tasks: tasks, color: tones.color(ofModule: module.id))
                    }
                    .padding(.vertical, 6)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .help(module.description)
                .onHover { inside in
                    if inside { highlighted = .module(module.id) } else if highlighted == .module(module.id) { highlighted = nil }
                }
            }
        }
    }

    private var labels: some View {
        VStack(alignment: .leading, spacing: 2) {
            heading(String(localized: "Labels"))
            if model.labels.isEmpty {
                empty(String(localized: "Mark work that belongs together, like Design."), String(localized: "Add Labels…")) { model.projectBeingEdited = project }
            }
            ForEach(model.labels, id: \.id) { label in
                let count = report.tasks.filter { $0.labelIds.contains(label.id) && $0.status != .done }.count
                Button {
                    model.showWorkItems(label: label)
                } label: {
                    HStack(spacing: 10) {
                        Circle().fill(Palette.color(label.color)).frame(width: 9, height: 9)
                        Text(label.name).lineLimit(1)
                        Spacer(minLength: 8)
                        Text("\(count) open").font(.system(size: 13)).foregroundStyle(.secondary)
                    }
                    .font(.system(size: 14.5))
                    .frame(minHeight: 30)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .onHover { inside in
                    if inside { highlighted = .label(label.id) } else if highlighted == .label(label.id) { highlighted = nil }
                }
            }
        }
    }

    private func empty(_ text: String, _ action: String, perform: @escaping () -> Void) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(text).font(.system(size: 13.5)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Button(action, action: perform).glassButton().controlSize(.small)
        }
    }
}

/// A module's items as a row of cells in its tone: full when done, half when in progress.
private struct ModuleBar: View {
    let tasks: [TaskItem]
    let color: Color

    var body: some View {
        HStack(spacing: tasks.count > 30 ? 0 : 2) {
            if tasks.isEmpty { Capsule().fill(.quaternary) }
            ForEach(tasks, id: \.id) { task in
                Rectangle().fill(task.status == .done ? AnyShapeStyle(color) : task.status == .doing ? AnyShapeStyle(color.opacity(0.5)) : AnyShapeStyle(.quaternary))
            }
        }
        .frame(height: 6)
        .clipShape(Capsule())
    }
}
