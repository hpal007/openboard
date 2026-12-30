import OpenBoardCore
import SwiftUI

// What the Home pages share: a circle that finishes a work item, its row, fields of color, and the projects.

/// Finishes a work item from a page, with a moment to undo it (`finishesTasks`).
struct FinishTask {
    let run: (TaskItem) -> Void
    func callAsFunction(_ task: TaskItem) { run(task) }
}

private struct FinishTaskKey: EnvironmentKey {
    static let defaultValue = FinishTask { _ in }
}

extension EnvironmentValues {
    var finishTask: FinishTask {
        get { self[FinishTaskKey.self] }
        set { self[FinishTaskKey.self] = newValue }
    }
}

/// Lets the circles on a page finish work items, with a bar to undo it for a moment.
private struct FinishesTasks: ViewModifier {
    let model: AppModel
    @ViewState private var finished: FinishedTask?

    func body(content: Content) -> some View {
        content
            .environment(\.finishTask, FinishTask { finish($0) })
            .overlay(alignment: .bottom) {
                if let finished {
                    UndoBar(title: finished.task.title) { undo(finished) }
                        .padding(.bottom, 24)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .task(id: finished?.id) {
                guard finished != nil else { return }
                do { try await Task.sleep(for: .seconds(6)) } catch { return }
                withAnimation(.snappy(duration: 0.25)) { finished = nil }
            }
    }

    private func finish(_ task: TaskItem) {
        let lane = model.tasks.filter { $0.laneId == task.laneId }.sorted { $0.sortOrder < $1.sortOrder }
        withAnimation(.snappy(duration: 0.28)) {
            model.setStatus(.done, of: task)
            if model.tasks.first(where: { $0.id == task.id })?.status == .done {
                finished = FinishedTask(task: task, index: lane.firstIndex { $0.id == task.id } ?? 0)
            }
        }
    }

    /// Puts the item back in its lane, where it was.
    private func undo(_ finished: FinishedTask) {
        withAnimation(.snappy(duration: 0.28)) {
            if let lane = model.lanes(forProject: finished.task.projectId).first(where: { $0.id == finished.task.laneId }) {
                model.moveTask(finished.task.id, to: lane, at: finished.index)
            }
            self.finished = nil
        }
    }
}

extension View {
    func finishesTasks(_ model: AppModel) -> some View { modifier(FinishesTasks(model: model)) }
}

/// The work item just finished, and where it was, so it can go back.
private struct FinishedTask: Identifiable {
    let id = UUID()
    let task: TaskItem
    let index: Int
}

private struct UndoBar: View {
    let title: String
    let undo: () -> Void

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
            Text("“\(title)” is done").lineLimit(1).truncationMode(.middle).frame(maxWidth: 320)
            Button("Undo", action: undo)
                .buttonStyle(.plain)
                .fontWeight(.semibold)
                .foregroundStyle(.tint)
        }
        .font(.system(size: 13.5))
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 18)
        .frame(height: 42)
        .liquidGlass(in: Capsule())
        .shadow(color: .black.opacity(0.18), radius: 14, y: 5)
    }
}

/// A work item dragged to another day of the week, or to another place on the project's map.
nonisolated struct HomeDrag: Codable, Transferable {
    let id: String

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .data)
    }
}

/// The circle in front of a work item. A click fills it, and the item is done.
struct DoneCircle: View {
    let task: TaskItem
    var color: Color = .secondary
    @Environment(\.finishTask) private var finishTask
    @ViewState private var isDone = false
    @ViewState private var isHovered = false

    var body: some View {
        Button {
            isDone.toggle()
        } label: {
            ZStack {
                Circle().strokeBorder(color, lineWidth: 1.5).opacity(isDone ? 0 : 1)
                Circle().fill(color).scaleEffect(isDone ? 1 : 0.2).opacity(isDone ? 1 : 0)
                Image(systemName: "checkmark")
                    .font(.system(size: 8.5, weight: .heavy))
                    .foregroundStyle(isDone ? AnyShapeStyle(.background) : AnyShapeStyle(color))
                    .opacity(isDone || isHovered ? 1 : 0)
            }
            .frame(width: 17, height: 17)
            .padding(8)
            .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .padding(-8)
        .focusEffectDisabled()
        .onHover { isHovered = $0 }
        .animation(.snappy(duration: 0.2), value: isDone)
        .help("Mark as Done")
        .accessibilityLabel("Mark \(task.title) as done")
        .task(id: isDone) {
            guard isDone else { return }
            do { try await Task.sleep(for: .milliseconds(350)) } catch { return }
            finishTask(task)
        }
    }
}

/// A work item on one line: finish it, whose project it is, open it beside the page, and when it is due.
struct HomeRow: View {
    let model: AppModel
    let task: TaskItem
    var circle: Color = .secondary
    var note: String?
    var noteColor: Color = .secondary
    var showsProjectName = true
    /// Off where the project is clear from the place.
    var showsProject = true
    @ViewState private var isHovered = false

    var body: some View {
        let project = model.project(withID: task.projectId)
        let isOpen = model.selectedTaskID == task.id
        HStack(spacing: 12) {
            DoneCircle(task: task, color: circle)
            Button {
                model.openBeside(task)
            } label: {
                HStack(spacing: 10) {
                    if showsProject { ProjectBadge(project: project) }
                    Text(task.title)
                        .font(.system(size: 15))
                        .lineLimit(1)
                        .layoutPriority(1)
                    TaskMarks(model: model, task: task)
                    Spacer(minLength: 8)
                }
                .frame(minHeight: 38)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .focusEffectDisabled()
            .accessibilityLabel("\(task.title), \(project?.name ?? "")")
            DueNote(model: model, task: task, note: note, color: noteColor, isActive: isHovered)
                .font(.system(size: 13))
            if showsProject, showsProjectName, let project {
                Button {
                    model.destination = .project(project.id)
                } label: {
                    Text(project.name)
                        .font(.system(size: 12.5, weight: .medium))
                        .lineLimit(1)
                        .padding(.horizontal, 9)
                        .frame(height: 23)
                        .background(Capsule().fill(Palette.color(project.color).opacity(0.2)))
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .frame(width: 150, alignment: .trailing)
                .help("Open \(project.name)")
            }
        }
        .padding(.horizontal, 10)
        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(.quaternary.opacity(isOpen ? 0.9 : isHovered ? 0.5 : 0)))
        .padding(.horizontal, -10)
        .onHover { isHovered = $0 }
        .contextMenu { HomeTaskMenu(model: model, task: task) }
    }
}

/// What else matters about an item: its type when it isn't a plain task, high priority, and whether it is blocked.
struct TaskMarks: View {
    let model: AppModel
    let task: TaskItem

    var body: some View {
        if task.kind != .task {
            Image(systemName: task.kind.symbol).font(.system(size: 12, weight: .semibold)).foregroundStyle(task.kind.color).help(task.kind.title)
        }
        if task.priority == .urgent || task.priority == .high {
            PriorityIcon(priority: task.priority).font(.system(size: 12)).help("\(task.priority.title) priority")
        }
        if model.blockedTaskIDs.contains(task.id) {
            Image(systemName: "nosign").font(.system(size: 12, weight: .semibold)).foregroundStyle(.red).help("Blocked by another work item")
        }
    }
}

/// The usual menu of a work item, with the way to its board first: on Home a click opens it beside the page.
struct HomeTaskMenu: View {
    let model: AppModel
    let task: TaskItem

    var body: some View {
        Button("Show on Board") { model.open(task) }
        Divider()
        TaskMenu(model: model, task: task)
    }
}

/// A finished item: what it was, and when.
struct HomeDoneRow: View {
    let model: AppModel
    let task: TaskItem

    var body: some View {
        Button {
            model.openBeside(task)
        } label: {
            HStack(spacing: 12) {
                Image(systemName: "checkmark.circle.fill").font(.system(size: 16)).frame(width: 17)
                    .foregroundStyle(Palette.color(model.project(withID: task.projectId)?.color ?? ""))
                Text(task.title).font(.system(size: 15)).strikethrough().lineLimit(1)
                Spacer(minLength: 8)
                if let at = task.completedAt {
                    Text(Date(timeIntervalSince1970: Double(at) / 1000).formatted(date: .omitted, time: .shortened)).font(.system(size: 13))
                }
            }
            .foregroundStyle(.secondary)
            .frame(minHeight: 34)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .contextMenu { HomeTaskMenu(model: model, task: task) }
    }
}

/// A project's color made deep enough for white words, and still itself: orange and yellow would turn brown
/// if they only got darker, so they lean to red as well.
struct FieldColor {
    let base: Color
    let light: Color

    init(_ color: Color, in environment: EnvironmentValues) {
        let resolved = color.resolve(in: environment)
        let source = NSColor(srgbRed: CGFloat(resolved.red), green: CGFloat(resolved.green), blue: CGFloat(resolved.blue), alpha: 1)
        var hue: CGFloat = 0, saturation: CGFloat = 0, brightness: CGFloat = 0
        source.getHue(&hue, saturation: &saturation, brightness: &brightness, alpha: nil)
        if saturation > 0.15, hue > 0.04, hue < 0.19 {
            hue = hue < 0.11 ? max(0.035, hue - 0.045) : hue - 0.05
            saturation = max(saturation, 0.88)
        }
        brightness = min(brightness, 0.86)
        var made = NSColor(hue: hue, saturation: saturation, brightness: brightness, alpha: 1)
        while Self.contrastWithWhite(made) < 4.7, brightness > 0.2 {
            brightness -= 0.02
            made = NSColor(hue: hue, saturation: saturation, brightness: brightness, alpha: 1)
        }
        base = Color(nsColor: made)
        // The lit corner is where the words start, so it stays readable as well.
        var lit = min(1, brightness + 0.1)
        while Self.contrastWithWhite(NSColor(hue: hue, saturation: saturation * 0.95, brightness: lit, alpha: 1)) < 4, lit > brightness {
            lit -= 0.01
        }
        light = Color(nsColor: NSColor(hue: hue, saturation: saturation * 0.95, brightness: lit, alpha: 1))
    }

    static func contrastWithWhite(_ color: NSColor) -> CGFloat {
        guard let color = color.usingColorSpace(.sRGB) else { return 1 }
        func linear(_ value: CGFloat) -> CGFloat { value <= 0.04045 ? value / 12.92 : pow((value + 0.055) / 1.055, 2.4) }
        let luminance = 0.2126 * linear(color.redComponent) + 0.7152 * linear(color.greenComponent) + 0.0722 * linear(color.blueComponent)
        return 1.05 / (luminance + 0.05)
    }
}

/// A field of color with white words on it: lit like Liquid Glass, or flat when Settings › Appearance ›
/// Interface style is Solid.
struct HomeField<S: InsettableShape>: ViewModifier {
    let color: Color
    let shape: S
    @Environment(\.self) private var environment
    @AppStorage(SettingKey.interfaceStyle) private var interfaceStyle: SurfaceStyle = .glass

    func body(content: Content) -> some View {
        let field = FieldColor(color, in: environment)
        let colored = content.foregroundStyle(.white).environment(\.colorScheme, .dark)
        #if canImport(SwiftUI, _version: 7.0)
        if interfaceStyle == .glass, #available(macOS 26, *) {
            colored
                .background {
                    ZStack {
                        shape.fill(field.base)
                        // Light from the top left, as on the app's other glass.
                        shape.fill(RadialGradient(colors: [field.light, field.light.opacity(0)], center: .topLeading,
                                                  startRadius: 0, endRadius: 620))
                    }
                }
                .glassEffect(.clear, in: shape)
        } else {
            colored.background { shape.fill(field.base) }
        }
        #else
        colored.background { shape.fill(field.base) }
        #endif
    }
}

extension View {
    func homeField(_ color: Color, in shape: some InsettableShape) -> some View {
        modifier(HomeField(color: color, shape: shape))
    }
}

/// Every project as a field of its color, wider the more work it has open.
struct ProjectStrip: View {
    let model: AppModel
    let agenda: HomeAgenda
    @AppStorage(SettingKey.homeShape) private var homeShape: HomeShape = .rounded

    var body: some View {
        let isRounded = homeShape == .rounded
        ShareRow(spacing: isRounded ? 8 : 0, minWidth: 148) {
            ForEach(model.projects, id: \.id) { project in
                let count = agenda.openCounts[project.id] ?? 0
                Button {
                    model.destination = .project(project.id)
                } label: {
                    HStack(alignment: .top, spacing: 8) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(project.name).font(.system(size: 14, weight: .semibold)).lineLimit(1)
                            Text(count == 0 ? String(localized: "All done") : String(localized: "\(count) open")).font(.system(size: 13)).opacity(0.86)
                        }
                        Spacer(minLength: 0)
                        ProjectTile(icon: project.icon, size: 24).opacity(0.9)
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .homeField(Palette.color(project.color), in: RoundedRectangle(cornerRadius: isRounded ? 16 : 0, style: .continuous))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .layoutValue(key: ShareKey.self, value: CGFloat(max(1, count)))
                .accessibilityLabel("\(project.name), \(count) open")
            }
        }
    }
}

nonisolated struct ShareKey: LayoutValueKey {
    static let defaultValue: CGFloat = 1
}

/// Views side by side over the whole width, each as wide as its share, but never under `minWidth`. With no
/// room for that they go on more rows.
nonisolated struct ShareRow: Layout {
    var spacing: CGFloat
    var minWidth: CGFloat

    static func widths(_ shares: [CGFloat], in width: CGFloat, spacing: CGFloat, minWidth: CGFloat) -> [[CGFloat]] {
        guard !shares.isEmpty else { return [] }
        let perRow = max(1, min(shares.count, Int((width + spacing) / (minWidth + spacing))))
        return stride(from: 0, to: shares.count, by: perRow).map { start in
            let row = Array(shares[start..<min(start + perRow, shares.count)])
            let room = max(0, width - spacing * CGFloat(row.count - 1))
            var fixed = Set<Int>()
            // Those that would come out too narrow get the minimum; the others share what is left.
            while true {
                let left = room - CGFloat(fixed.count) * minWidth
                let total = row.indices.filter { !fixed.contains($0) }.map { row[$0] }.reduce(0, +)
                let narrow = row.indices.filter { !fixed.contains($0) && total > 0 && left * row[$0] / total < minWidth }
                if narrow.isEmpty || fixed.count + narrow.count >= row.count {
                    return row.indices.map { index in
                        fixed.contains(index) ? minWidth : total > 0 ? max(0, left * row[index] / total) : room / CGFloat(row.count)
                    }
                }
                fixed.formUnion(narrow)
            }
        }
    }

    private func rows(_ width: CGFloat, _ subviews: Subviews) -> (widths: [[CGFloat]], height: CGFloat) {
        let widths = Self.widths(subviews.map { $0[ShareKey.self] }, in: width, spacing: spacing, minWidth: minWidth)
        return (widths, subviews.map { $0.sizeThatFits(ProposedViewSize(width: minWidth, height: nil)).height }.max() ?? 0)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.map { $0.isFinite ? $0 : 800 } ?? 800
        let (widths, height) = rows(width, subviews)
        return CGSize(width: width, height: CGFloat(widths.count) * (height + spacing) - (widths.isEmpty ? 0 : spacing))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (widths, height) = rows(bounds.width, subviews)
        var index = 0
        for (row, rowWidths) in widths.enumerated() {
            var x = bounds.minX
            for width in rowWidths {
                subviews[index].place(at: CGPoint(x: x, y: bounds.minY + CGFloat(row) * (height + spacing)),
                                      proposal: ProposedViewSize(width: width, height: height))
                x += width + spacing
                index += 1
            }
        }
    }
}

/// A list that shows its first items and a button for the rest.
struct HomeList<Row: View>: View {
    let tasks: [TaskItem]
    var limit = 6
    var spacing: CGFloat = 0
    @ViewBuilder let row: (TaskItem) -> Row
    @ViewState private var showsAll = false

    var body: some View {
        // One more than the limit is shown rather than hidden behind a button.
        let shown = showsAll || tasks.count <= limit + 1 ? tasks : Array(tasks.prefix(limit))
        VStack(alignment: .leading, spacing: spacing) {
            ForEach(shown, id: \.id, content: row)
            if shown.count < tasks.count {
                Button("Show \(tasks.count - shown.count) more") {
                    withAnimation(.snappy(duration: 0.25)) { showsAll = true }
                }
                .buttonStyle(.plain)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .padding(.vertical, 9)
                .padding(.leading, 29)
            }
        }
    }
}
