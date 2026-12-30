import OpenBoardCore
import SwiftUI

/// Home as a page of a day planner: the date, one sentence on how things stand, and one list by when.
struct HomeDayPage: View {
    let model: AppModel
    let agenda: HomeAgenda
    @AppStorage(SettingKey.accent) private var accentChoice: AccentChoice = .blue
    @AppStorage(SettingKey.homeGroup) private var grouping: HomeGroup = .time
    @ViewState private var size = CGSize(width: 900, height: 700)

    private var accent: Color { accentChoice.color ?? .accentColor }

    private var isNarrow: Bool { size.width < 680 }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                header
                    .padding(.bottom, 34)
                if grouping == .time {
                    section(String(localized: "New"), color: .secondary) { HomeQuickAdd(model: model) }
                } else {
                    Divider().opacity(0.7)
                    HomeQuickAdd(model: model).padding(.vertical, 7)
                }
                switch grouping {
                case .time: byTime
                case .project: byProject
                }
                if agenda.queue.isEmpty, model.homeFilter.isActive {
                    Button("Show Everything") { withAnimation(.snappy(duration: 0.25)) { model.homeFilter = HomeFilter() } }
                        .glassButton()
                        .padding(.vertical, 14)
                }
                if !agenda.finishedToday.isEmpty {
                    section(String(localized: "Done today"), color: .secondary) {
                        HomeList(tasks: agenda.finishedToday, limit: 3) { HomeDoneRow(model: model, task: $0) }
                    }
                }
                if grouping == .time, model.homeFilter.projectID == nil {
                    section(String(localized: "Projects"), color: .secondary) { DayProjects(model: model, agenda: agenda) }
                }
            }
            .padding(.horizontal, isNarrow ? 28 : 60)
            .padding(.top, isNarrow ? 36 : 48)
            .padding(.bottom, 28)
            .frame(maxWidth: 1000, minHeight: size.height, alignment: .topLeading)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
    }

    @ViewBuilder
    private var byTime: some View {
        group(String(localized: "Late"), agenda.late, color: .red, circle: .red) { HomeAgenda.dueNote($0) }
        group(String(localized: "Today"), agenda.today, color: .primary, circle: accent) { _ in nil }
        group(String(localized: "Coming up"), agenda.comingUp) { HomeAgenda.dueNote($0) }
        group(String(localized: "In progress"), agenda.started, circle: .orange) { _ in nil }
        group(String(localized: "Up next"), agenda.next, limit: 4) { HomeAgenda.dueNote($0) }
    }

    /// Each project with its own work under it, the most pressing first.
    private var byProject: some View {
        ForEach(model.projects.filter { model.homeFilter.projectID == nil || $0.id == model.homeFilter.projectID }, id: \.id) { project in
            let tasks = agenda.queue.filter { $0.projectId == project.id }
            if !tasks.isEmpty || !model.homeFilter.isActive {
                VStack(alignment: .leading, spacing: 4) {
                    DayProjectHeading(model: model, project: project)
                    if tasks.isEmpty {
                        Text("Nothing is waiting here.").font(.system(size: 14)).foregroundStyle(.secondary).padding(.leading, 29).frame(minHeight: 34)
                    }
                    HomeList(tasks: tasks, limit: 5) { task in
                        let isLate = agenda.late.contains { $0.id == task.id }
                        let agent = HomeAgenda.agentNote(task)
                        HomeRow(model: model, task: task, circle: isLate ? .red : task.status == .doing ? .orange : .secondary,
                                note: agent ?? HomeAgenda.dueNote(task), noteColor: agent != nil ? accent : isLate ? .red : .secondary,
                                showsProject: false)
                    }
                }
                .padding(.bottom, 26)
            }
        }
    }

    /// The day's digits set close; the last keeps its own width, or its edge would be cut off.
    private var dayNumber: Text {
        let digits = String(Calendar.current.component(.day, from: .now))
        let font = Font.system(size: isNarrow ? 92 : 136, weight: .ultraLight)
        let head = Text(String(digits.dropLast())).font(font).tracking(isNarrow ? -5 : -8)
        return Text("\(head)\(Text(String(digits.suffix(1))).font(font))")
    }

    private var header: some View {
        HStack(alignment: .center, spacing: isNarrow ? 18 : 26) {
            dayNumber
                .lineLimit(1)
                .fixedSize()
                // The digits' own space above and below would push the list away.
                .padding(.vertical, isNarrow ? -16 : -26)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 7) {
                Text(Date.now.formatted(.dateTime.weekday(.wide)) + ", " + Date.now.formatted(.dateTime.month(.wide)))
                    .font(.system(size: isNarrow ? 22 : 28, weight: .semibold))
                    .accessibilityLabel(Date.now.formatted(date: .complete, time: .omitted))
                Text(agenda.summary)
                    .font(.system(size: isNarrow ? 14 : 16))
                    .foregroundStyle(.secondary)
                    .lineSpacing(3)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: 440, alignment: .leading)
        }

    }

    @ViewBuilder
    private func group(_ title: String, _ tasks: [TaskItem], color: Color = .secondary, circle: Color = .secondary,
                       limit: Int = 6, note: @escaping (TaskItem) -> String?) -> some View {
        if !tasks.isEmpty {
            section(title, color: color) {
                HomeList(tasks: tasks, limit: limit) { task in
                    let agent = HomeAgenda.agentNote(task)
                    HomeRow(model: model, task: task, circle: agent == nil ? circle : accent, note: agent ?? note(task),
                            noteColor: agent != nil ? accent : color == .red ? .red : .secondary,
                            showsProjectName: size.width > 800, showsProject: model.homeFilter.projectID == nil)
                }
            }
        }
    }

    /// A line, the name of the part at the side, and what is in it.
    @ViewBuilder
    private func section(_ title: String, color: Color, @ViewBuilder content: () -> some View) -> some View {
        Divider().opacity(0.7)
        let heading = Text(title).font(.system(size: 13.5, weight: .semibold)).foregroundStyle(color)
        if isNarrow {
            VStack(alignment: .leading, spacing: 0) {
                heading.padding(.top, 12)
                content()
            }
            .padding(.bottom, 8)
        } else {
            HStack(alignment: .top, spacing: 24) {
                heading
                    .frame(width: 92, alignment: .leading)
                    .padding(.top, 11)
                content()
            }
            .padding(.vertical, 7)
        }
    }
}

/// A project over its own work: its badge, name, how far it is, and the way to it.
private struct DayProjectHeading: View {
    let model: AppModel
    let project: Project

    var body: some View {
        let progress = TaskProgress(model.tasks.filter { $0.projectId == project.id })
        let color = Palette.color(project.color)
        Button {
            model.destination = .project(project.id)
        } label: {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 11) {
                    ProjectBadge(project: project, size: 26)
                    Text(project.name).font(.system(size: 18, weight: .semibold)).lineLimit(1)
                    Spacer(minLength: 8)
                    Text(progress.total == 0 ? String(localized: "empty") : String(localized: "\(progress.done) of \(progress.total) done")).font(.system(size: 13)).foregroundStyle(.secondary)
                }
                GeometryReader { geometry in
                    ZStack(alignment: .leading) {
                        Capsule().fill(.quaternary)
                        Capsule().fill(color).frame(width: geometry.size.width * progress.fraction)
                    }
                }
                .frame(height: 2)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .help("Open \(project.name)")
        .padding(.top, 14)
    }
}

/// The projects as the last part of the day's list: name, open work, and a line that fills as it gets done.
private struct DayProjects: View {
    let model: AppModel
    let agenda: HomeAgenda

    var body: some View {
        ShareRow(spacing: 28, minWidth: 168) {
            ForEach(model.projects, id: \.id) { project in
                DayProject(model: model, project: project, open: agenda.openCounts[project.id] ?? 0)
            }
        }
    }
}

private struct DayProject: View {
    let model: AppModel
    let project: Project
    let open: Int
    @ViewState private var isHovered = false

    var body: some View {
        let progress = TaskProgress(model.tasks.filter { $0.projectId == project.id })
        let color = Palette.color(project.color)
        Button {
            model.destination = .project(project.id)
        } label: {
            VStack(alignment: .leading, spacing: 11) {
                HStack(spacing: 8) {
                    ProjectBadge(project: project, size: 20)
                    Text(project.name).font(.system(size: 15)).lineLimit(1)
                    Spacer(minLength: 6)
                    Text(progress.total == 0 ? String(localized: "empty") : open == 0 ? String(localized: "all done") : String(localized: "\(open) open"))
                        .font(.system(size: 13)).foregroundStyle(.secondary)
                }
                GeometryReader { geometry in
                    ZStack(alignment: .leading) {
                        Capsule().fill(.quaternary)
                        Capsule().fill(color).frame(width: geometry.size.width * progress.fraction)
                    }
                }
                .frame(height: 2)
            }
            .padding(.vertical, 9)
            .contentShape(Rectangle())
            .background {
                RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Color.primary.opacity(isHovered ? 0.06 : 0)).padding(.horizontal, -9)
            }
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .onHover { isHovered = $0 }
        .accessibilityLabel("\(project.name), \(open) open, \(progress.percent) done")
    }
}
