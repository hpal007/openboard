import OpenBoardCore
import SwiftUI

/// Home as the week ahead: today wide and in color, the six days after it beside it, and under them what
/// has no date.
struct HomeWeekPage: View {
    let model: AppModel
    let agenda: HomeAgenda
    @AppStorage(SettingKey.homeShape) private var homeShape: HomeShape = .rounded
    @AppStorage(SettingKey.accent) private var accentChoice: AccentChoice = .blue
    @ViewState private var size = CGSize(width: 1000, height: 700)
    @ViewState private var undatedHeight: CGFloat = 200
    /// The day under the pointer, and the one a work item is dragged over, as days from today.
    @ViewState private var hoveredDay: Int?
    @ViewState private var targetDay: Int?

    /// Not zero: SwiftUI takes what has no opacity away from VoiceOver and from clicks.
    private static let unseen = 0.011

    private var isRounded: Bool { homeShape == .rounded }
    private var accent: Color { accentChoice.color ?? .accentColor }
    private var gutter: CGFloat { size.width < 760 ? 24 : 40 }
    private var dayWidth: CGFloat { max(112, (size.width - todayWidth - (isRounded ? 12 : 0)) / 6) }
    private var todayWidth: CGFloat { min(340, max(236, size.width * 0.28)) }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .firstTextBaseline) {
                    Text("Your week").font(.system(size: 32, weight: .semibold)).tracking(-0.4)
                    Spacer(minLength: 16)
                    Text(range).font(.system(size: 14)).foregroundStyle(.secondary)
                }
                .padding(.horizontal, gutter)
                .padding(.top, 36)
                .padding(.bottom, 24)
                ScrollView(.horizontal) {
                    HStack(alignment: .top, spacing: 0) {
                        today
                        ForEach(1...6, id: \.self) { offset in
                            day(offset)
                        }
                    }
                    .frame(minHeight: max(280, size.height - 100 - undatedHeight), alignment: .top)
                    .fixedSize(horizontal: false, vertical: true)
                }
                .scrollIndicators(.never)
                .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
                undated
                    .padding(.horizontal, gutter)
                    .padding(.top, 26)
                    .padding(.bottom, 30)
                    .overlay(alignment: .top) { Divider().opacity(isRounded ? 0 : 0.7) }
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { undatedHeight = $0 }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
    }

    private var range: String {
        let last = Calendar.current.date(byAdding: .day, value: 6, to: .now) ?? .now
        let due = agenda.today.count + agenda.comingUp.count
        let days = (Date.now..<last).formatted(.interval.day().month(.wide))
        return due == 0 ? days : "\(days), \(due) due"
    }

    private var today: some View {
        VStack(alignment: .leading, spacing: 20) {
            HStack(alignment: .firstTextBaseline, spacing: 9) {
                Text(Date.now.formatted(.dateTime.day())).font(.system(size: 50, weight: .light)).tracking(-1.5)
                Text("Today").font(.system(size: 16, weight: .semibold))
                Spacer(minLength: 0)
                addButton(0).opacity(hoveredDay == 0 ? 1 : Self.unseen)
            }
            .frame(height: 56)
            if agenda.late.isEmpty && agenda.today.isEmpty {
                Text(agenda.queue.isEmpty ? String(localized: "Nothing is due.") : String(localized: "Nothing is due. Drag something here to do it today.")).font(.system(size: 14)).opacity(0.92)
            }
            HomeList(tasks: agenda.late + agenda.today, limit: 5, spacing: 16) { task in
                let isLate = agenda.late.contains { $0.id == task.id }
                HStack(alignment: .firstTextBaseline, spacing: 11) {
                    DoneCircle(task: task, color: .white)
                        .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + 6 }
                    opener(task) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(task.title).font(.system(size: 16.5, weight: .semibold)).lineLimit(3)
                                .multilineTextAlignment(.leading)
                            HStack(spacing: 6) {
                                let project = model.project(withID: task.projectId)
                                ProjectBadge(project: project, size: 18)
                                    .overlay(RoundedRectangle(cornerRadius: 5, style: .continuous).strokeBorder(.white.opacity(0.55)))
                                Text([project?.name, isLate ? String(localized: "late \(HomeAgenda.dueNote(task) ?? "")") : HomeAgenda.agentNote(task)]
                                    .compactMap(\.self).joined(separator: ", "))
                                    .font(.system(size: 13, weight: isLate ? .semibold : .regular)).lineLimit(2).multilineTextAlignment(.leading)
                            }
                        }
                    }
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.leading, isRounded ? 22 : gutter)
        .padding(.trailing, 16)
        .padding(.vertical, 20)
        .frame(width: todayWidth - (isRounded ? 12 : 0), alignment: .topLeading)
        .frame(maxHeight: .infinity, alignment: .top)
        .homeField(accent, in: RoundedRectangle(cornerRadius: isRounded ? 22 : 0, style: .continuous))
        .overlay {
            if targetDay == 0 {
                RoundedRectangle(cornerRadius: isRounded ? 22 : 0, style: .continuous).strokeBorder(.white.opacity(0.9), lineWidth: 2)
            }
        }
        .modifier(DayTarget(offset: 0, hovered: $hoveredDay, target: $targetDay, reschedule: reschedule))
        .padding(.leading, isRounded ? 12 : 0)
    }

    private func day(_ offset: Int) -> some View {
        let key = Day.string(daysFromToday: offset)
        let date = Day.date(from: key) ?? .now
        let tasks = agenda.comingUp.filter { $0.dueDate == key }
        return VStack(alignment: .leading, spacing: 18) {
            HStack(alignment: .bottom) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(date.formatted(.dateTime.day())).font(.system(size: 24, weight: .light))
                    Text(date.formatted(.dateTime.weekday(.abbreviated))).font(.system(size: 13))
                }
                .foregroundStyle(tasks.isEmpty ? .secondary : .primary)
                Spacer(minLength: 0)
                addButton(offset).foregroundStyle(.secondary).opacity(hoveredDay == offset ? 1 : Self.unseen)
            }
            .frame(height: 56, alignment: .bottom)
            ForEach(tasks, id: \.id) { task in
                let project = model.project(withID: task.projectId)
                VStack(alignment: .leading, spacing: 7) {
                    HStack(spacing: 8) {
                        DoneCircle(task: task, color: Palette.color(project?.color ?? ""))
                        ProjectBadge(project: project, size: 18)
                        TaskMarks(model: model, task: task)
                    }
                    opener(task) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(task.title).font(.system(size: 13.5, weight: .medium)).lineLimit(4)
                                .multilineTextAlignment(.leading)
                            Text(HomeAgenda.agentNote(task) ?? project?.name ?? "")
                                .font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.leading, 16)
        .padding(.trailing, 8)
        .padding(.vertical, 20)
        .frame(width: dayWidth, alignment: .topLeading)
        .frame(maxHeight: .infinity, alignment: .top)
        .background {
            RoundedRectangle(cornerRadius: isRounded ? 16 : 0, style: .continuous)
                .fill(targetDay == offset ? AnyShapeStyle(accent.opacity(0.16)) : AnyShapeStyle(.clear))
                .padding(.horizontal, isRounded ? 4 : 0)
        }
        .overlay(alignment: .leading) {
            if offset > 1 { Rectangle().fill(.separator).frame(width: 1).opacity(0.6).padding(.vertical, isRounded ? 20 : 0) }
        }
        .modifier(DayTarget(offset: offset, hovered: $hoveredDay, target: $targetDay, reschedule: reschedule))
    }

    /// Opens the item on a click, and lets it be dragged to another day.
    private func opener(_ task: TaskItem, @ViewBuilder label: () -> some View) -> some View {
        Button {
            model.openBeside(task)
        } label: {
            label()
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .contextMenu { HomeTaskMenu(model: model, task: task) }
        .draggable(HomeDrag(id: task.id)) {
            Text(task.title).font(.system(size: 13, weight: .medium)).lineLimit(1).padding(.horizontal, 12).padding(.vertical, 8)
        }
    }

    private func addButton(_ offset: Int) -> some View {
        Button {
            if let id = model.homeFilter.projectID { model.beginNewTask(inProject: id) } else { model.beginNewTask() }
            model.taskDraft?.dueDate = Day.string(daysFromToday: offset)
        } label: {
            Image(systemName: "plus").font(.system(size: 12, weight: .semibold)).frame(width: 24, height: 24).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .help("New work item due this day")
        .accessibilityLabel("New work item due \(Day.label(for: Day.string(daysFromToday: offset)))")
    }

    private func reschedule(_ id: String, _ offset: Int) -> Bool {
        guard let task = model.tasks.first(where: { $0.id == id }) else { return false }
        var edited = task
        edited.dueDate = Day.string(daysFromToday: offset)
        withAnimation(.snappy(duration: 0.28)) { model.save(edited, from: task) }
        return true
    }

    private var undated: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 250), spacing: 40, alignment: .topLeading)], alignment: .leading, spacing: 26) {
            section(String(localized: "In progress"), agenda.started, String(localized: "Nothing else is in progress."))
            section(String(localized: "Up next"), agenda.next, String(localized: "Nothing is waiting in To Do."))
            VStack(alignment: .leading, spacing: 4) {
                Text("Projects").font(.system(size: 14, weight: .semibold)).padding(.bottom, 4)
                ForEach(model.projects, id: \.id) { project in
                    Button {
                        model.destination = .project(project.id)
                    } label: {
                        HStack(spacing: 10) {
                            ProjectBadge(project: project, size: 18)
                            Text(project.name).lineLimit(1)
                            Spacer(minLength: 8)
                            Text("\(agenda.openCounts[project.id] ?? 0) open").foregroundStyle(.secondary)
                        }
                        .font(.system(size: 14))
                        .frame(minHeight: 30)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .focusEffectDisabled()
                }
            }
        }
    }

    private func section(_ title: String, _ tasks: [TaskItem], _ empty: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.system(size: 14, weight: .semibold)).padding(.bottom, 4)
            if tasks.isEmpty {
                Text(empty).font(.system(size: 14)).foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 30, alignment: .leading)
            }
            HomeList(tasks: tasks, limit: 3) { task in
                HStack(spacing: 11) {
                    DoneCircle(task: task, color: Palette.color(model.project(withID: task.projectId)?.color ?? ""))
                    opener(task) {
                        HStack(spacing: 8) {
                            ProjectBadge(project: model.project(withID: task.projectId), size: 18)
                            Text(task.title).lineLimit(1).layoutPriority(1)
                            TaskMarks(model: model, task: task)
                            Spacer(minLength: 0)
                            if let agent = HomeAgenda.agentNote(task) {
                                Text(agent).foregroundStyle(accent).lineLimit(1)
                            }
                        }
                        .font(.system(size: 14))
                        .frame(minHeight: 30)
                    }
                }
            }
        }
    }
}

/// Knows when the pointer is over a day, and takes work items dropped on it.
private struct DayTarget: ViewModifier {
    let offset: Int
    @Binding var hovered: Int?
    @Binding var target: Int?
    let reschedule: (String, Int) -> Bool

    func body(content: Content) -> some View {
        content
            .contentShape(Rectangle())
            .onHover { inside in
                if inside { hovered = offset } else if hovered == offset { hovered = nil }
            }
            .dropDestination(for: HomeDrag.self) { items, _ in
                items.first.map { reschedule($0.id, offset) } ?? false
            } isTargeted: { inside in
                if inside { target = offset } else if target == offset { target = nil }
            }
            .animation(.easeOut(duration: 0.12), value: hovered)
            .animation(.easeOut(duration: 0.12), value: target)
    }
}
