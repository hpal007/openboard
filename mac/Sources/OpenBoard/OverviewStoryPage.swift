import OpenBoardCore
import SwiftUI

/// The project on one line of time: what got done, what is late, today, and what comes.
struct ProjectStory {
    enum Moment { case done, late, today, coming, someday }

    struct Step: Identifiable {
        let id: String
        let moment: Moment
        let title: String
        let tasks: [TaskItem]
    }

    let steps: [Step]
    /// How many finished days are left out before the first step.
    let earlier: Int

    init(_ tasks: [TaskItem], day: String = Day.today, pastDays: Int = 4, dayOf: (Int64) -> String = { Day.string(from: Date(timeIntervalSince1970: Double($0) / 1000)) }) {
        let report = ProjectReport(tasks, day: day)
        let open = report.tasks.filter { $0.status != .done }
        let finished = Dictionary(grouping: report.tasks.filter { $0.status == .done }) { $0.completedAt.map(dayOf) ?? "" }
        let days = finished.keys.sorted()
        earlier = max(0, days.count - pastDays)
        var steps = days.suffix(pastDays).map { key in
            Step(id: "done-\(key)", moment: .done, title: key.isEmpty ? String(localized: "Done") : key == day ? String(localized: "Done today") : Self.name(of: key, from: day), tasks: finished[key] ?? [])
        }
        if !report.late.isEmpty { steps.append(Step(id: "late", moment: .late, title: String(localized: "Late"), tasks: report.late.sorted { ($0.dueDate ?? "") < ($1.dueDate ?? "") })) }
        let late = Set(report.late.map(\.id))
        let now = open.filter { !late.contains($0.id) && ($0.dueDate == day || $0.status == .doing) }
        steps.append(Step(id: "today", moment: .today, title: String(localized: "Today"), tasks: now))
        let placed = late.union(now.map(\.id))
        let coming = Dictionary(grouping: open.filter { !placed.contains($0.id) && $0.dueDate != nil }) { $0.dueDate ?? "" }
        steps += coming.keys.sorted().map { Step(id: $0, moment: .coming, title: Self.name(of: $0, from: day), tasks: coming[$0] ?? []) }
        let someday = open.filter { !placed.contains($0.id) && $0.dueDate == nil }
        if !someday.isEmpty { steps.append(Step(id: "someday", moment: .someday, title: String(localized: "Some day"), tasks: someday)) }
        self.steps = steps
    }

    /// The weekday within a week to either side, the date beyond it.
    private static func name(of key: String, from today: String) -> String {
        let label = Day.label(for: key)
        guard let date = Day.date(from: key), let now = Day.date(from: today), abs(date.timeIntervalSince(now)) < 6.5 * 86_400,
              ![Day.string(daysFromToday: -1), Day.string(daysFromToday: 1)].contains(key) else { return label }
        return date.formatted(.dateTime.weekday(.wide))
    }
}

struct OverviewStoryPage: View {
    let model: AppModel
    let project: Project
    @Environment(\.self) private var environment
    private let stored = StoredTileLook()
    @AppStorage(SettingKey.homeShape) private var shape: HomeShape = .rounded
    @ViewState private var size = CGSize(width: 1000, height: 700)
    @ViewState private var highlighted: TileFilter?
    @ViewState private var showsEarlier = false

    private var isNarrow: Bool { size.width < 720 }
    private var isRounded: Bool { shape == .rounded }
    private var gutter: CGFloat { isNarrow ? 26 : 50 }

    var body: some View {
        let report = ProjectReport(model.tasks)
        let story = ProjectStory(model.tasks, pastDays: showsEarlier ? .max : 4)
        let tones = TileTones(project: project, modules: model.modules, look: stored.look, in: environment)
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero(report)
                let layout = size.width < 860 ? AnyLayout(VStackLayout(alignment: .leading, spacing: 34)) : AnyLayout(HStackLayout(alignment: .top, spacing: 60))
                layout {
                    VStack(alignment: .leading, spacing: 0) {
                        if story.earlier > 0 {
                            Button(story.earlier == 1 ? String(localized: "Show 1 earlier day") : String(localized: "Show \(story.earlier) earlier days")) {
                                withAnimation(.snappy(duration: 0.25)) { showsEarlier = true }
                            }
                            .buttonStyle(.plain).font(.system(size: 13)).foregroundStyle(.secondary).padding(.leading, 128).padding(.bottom, 16)
                        }
                        ForEach(Array(story.steps.enumerated()), id: \.element.id) { index, step in
                            StoryStep(model: model, step: step, isLast: index == story.steps.count - 1, tones: tones, highlighted: highlighted,
                                      color: Palette.color(project.color))
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    OverviewDetails(model: model, project: project, report: report, tones: tones, highlighted: $highlighted, isNarrow: true, showsWork: false)
                        .frame(width: size.width < 860 ? nil : 270, alignment: .leading)
                }
                .padding(.horizontal, gutter)
                .padding(.top, 34)
                .padding(.bottom, 34)
            }
            .frame(minHeight: size.height, alignment: .topLeading)
        }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
    }

    private func hero(_ report: ProjectReport) -> some View {
        HStack(alignment: .bottom, spacing: 30) {
            VStack(alignment: .leading, spacing: 9) {
                Text(project.name)
                    .font(.system(size: isNarrow ? 32 : 48, weight: .bold)).tracking(isNarrow ? -0.6 : -1.3)
                    .lineLimit(2).minimumScaleFactor(0.7)
                Text(project.notes.isEmpty ? report.summary : project.notes)
                    .font(.system(size: 15.5)).lineLimit(3).opacity(0.94)
                    .frame(maxWidth: 520, alignment: .leading)
            }
            Spacer(minLength: 0)
            let percent = Int((TaskProgress(model.tasks).fraction * 100).rounded())
            HStack(alignment: .firstTextBaseline, spacing: 3) {
                Text("\(percent)").font(.system(size: isNarrow ? 64 : 92, weight: .light)).monospacedDigit().tracking(-3)
                    .contentTransition(.numericText(value: Double(percent)))
                Text("%").font(.system(size: isNarrow ? 22 : 32, weight: .light))
            }
            .fixedSize()
            .padding(.vertical, -14)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(percent) percent done")
        }
        .padding(.horizontal, isRounded ? gutter - 14 : gutter)
        .padding(.vertical, isNarrow ? 26 : 36)
        .frame(maxWidth: .infinity, alignment: .leading)
        .homeField(Palette.color(project.color), in: RoundedRectangle(cornerRadius: isRounded ? 24 : 0, style: .continuous))
        .padding([.horizontal, .top], isRounded ? 14 : 0)
    }
}

private struct StoryStep: View {
    let model: AppModel
    let step: ProjectStory.Step
    let isLast: Bool
    let tones: TileTones
    let highlighted: TileFilter?
    let color: Color

    var body: some View {
        let isToday = step.moment == .today, isDone = step.moment == .done
        HStack(alignment: .top, spacing: 16) {
            Text(step.title)
                .font(.system(size: 14, weight: isToday ? .semibold : .regular))
                .foregroundStyle(step.moment == .late ? AnyShapeStyle(.red) : isToday ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
                .lineLimit(1)
                .frame(width: 96, height: 24, alignment: .leading)
            VStack(spacing: 5) {
                ZStack {
                    switch step.moment {
                    case .done: Circle().fill(color)
                    case .late: Circle().fill(.red)
                    case .today: Circle().fill(.primary)
                    case .coming, .someday: Circle().strokeBorder(.secondary, lineWidth: 1.8)
                    }
                }
                .frame(width: isToday ? 14 : 12, height: isToday ? 14 : 12)
                .padding(.top, isToday ? 5 : 6)
                if !isLast {
                    Capsule().fill(isDone || step.moment == .late ? AnyShapeStyle(color) : AnyShapeStyle(.quaternary)).frame(width: 2).frame(maxHeight: .infinity)
                }
            }
            .frame(width: 16)
            VStack(alignment: .leading, spacing: 0) {
                if step.tasks.isEmpty {
                    Text("Nothing is planned for today.").font(.system(size: 14.5)).foregroundStyle(.secondary).frame(minHeight: 24)
                }
                HomeList(tasks: step.tasks, limit: isDone ? 4 : step.moment == .someday ? 5 : 8) { task in
                    item(task, isToday: isToday, isDone: isDone)
                }
            }
            .padding(.bottom, isLast ? 0 : 20)
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private func item(_ task: TaskItem, isToday: Bool, isDone: Bool) -> some View {
        let notes = [HomeAgenda.agentNote(task), step.moment == .late ? HomeAgenda.dueNote(task) : nil,
                     model.module(of: task)?.name].compactMap(\.self).joined(separator: ", ")
        return HStack(spacing: 11) {
            if isDone {
                Image(systemName: "checkmark").font(.system(size: 10, weight: .bold)).foregroundStyle(tones.color(of: task)).frame(width: 17)
            } else {
                DoneCircle(task: task, color: step.moment == .late ? .red : tones.color(of: task))
            }
            Button {
                model.openBeside(task)
            } label: {
                let title = Text(task.title)
                    .strikethrough(isDone)
                    .font(.system(size: isToday ? 18 : 15, weight: isToday ? .semibold : .regular))
                    .foregroundStyle(isDone || step.moment == .someday ? .secondary : .primary)
                    .lineLimit(1)
                // The notes give way when the title needs the room.
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .firstTextBaseline, spacing: 10) {
                        title
                        Text(notes).font(.system(size: 13)).foregroundStyle(.secondary).lineLimit(1)
                    }
                    title
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .frame(minHeight: isToday ? 32 : 26)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .focusEffectDisabled()
            .contextMenu { HomeTaskMenu(model: model, task: task) }
        }
        .opacity(highlighted.map { $0.matches(task) } ?? true ? 1 : 0.25)
        .animation(.easeOut(duration: 0.12), value: highlighted)
    }
}
