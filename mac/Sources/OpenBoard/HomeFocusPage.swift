import OpenBoardCore
import SwiftUI

/// Home with one thing first: the work item to start with, large and in color, then what comes after it.
struct HomeFocusPage: View {
    let model: AppModel
    let agenda: HomeAgenda
    @AppStorage(SettingKey.homeShape) private var homeShape: HomeShape = .rounded
    @AppStorage(SettingKey.accent) private var accentChoice: AccentChoice = .blue
    @Environment(\.finishTask) private var finishTask
    @ViewState private var size = CGSize(width: 1000, height: 700)
    /// How many were passed over with Not Now.
    @ViewState private var skipped = 0

    private var isRounded: Bool { homeShape == .rounded }
    private var accent: Color { accentChoice.color ?? .accentColor }
    private var isNarrow: Bool { size.width < 680 }
    private var gutter: CGFloat { isNarrow ? 28 : 52 }

    /// What an agent is on needs nobody else, so it isn't proposed while there is something free.
    private var candidates: [TaskItem] {
        let queue = agenda.queue
        let free = queue.filter { $0.agentSession != .working }
        return free.isEmpty ? queue : free
    }

    private var first: TaskItem? {
        candidates.isEmpty ? nil : candidates[skipped % candidates.count]
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if let first {
                    hero(first)
                } else {
                    caughtUp
                }
                after
                    .padding(.horizontal, gutter)
                    .padding(.vertical, 32)
                Spacer(minLength: 0)
                ProjectStrip(model: model, agenda: agenda)
                    .padding(isRounded ? 14 : 0)
            }
            .frame(minHeight: size.height, alignment: .topLeading)
        }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
    }

    private func color(of task: TaskItem) -> Color {
        agenda.late.contains { $0.id == task.id } ? .red : Palette.color(model.project(withID: task.projectId)?.color ?? "")
    }

    private static var date: String {
        Date.now.formatted(.dateTime.weekday(.wide).day().month(.wide))
    }

    private func reason(_ task: TaskItem) -> String {
        if agenda.late.contains(where: { $0.id == task.id }), let since = HomeAgenda.dueNote(task) { return String(localized: "Late \(since).") }
        if agenda.today.contains(where: { $0.id == task.id }) { return String(localized: "Due today.") }
        if task.status == .doing { return String(localized: "You have started this.") }
        if let due = HomeAgenda.dueNote(task), agenda.comingUp.contains(where: { $0.id == task.id }) {
            return task.dueDate == Day.string(daysFromToday: 1) ? String(localized: "Due tomorrow.") : String(localized: "Due on \(due).")
        }
        return String(localized: "Next on your list.")
    }

    private func hero(_ task: TaskItem) -> some View {
        let project = model.project(withID: task.projectId)
        let color = color(of: task)
        return VStack(alignment: .leading, spacing: isNarrow ? 16 : 22) {
            Text(Self.date).font(.system(size: isNarrow ? 14 : 16, weight: .medium)).opacity(0.92)
            Text(task.title)
                .font(.system(size: isNarrow ? 34 : task.title.count > 44 ? 42 : 56, weight: .bold))
                .tracking(isNarrow ? -0.6 : -1.4)
                .lineLimit(3)
                .minimumScaleFactor(0.6)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: 760, alignment: .leading)
            FlowLayout(spacing: 8) {
                Text(reason(task)).fontWeight(.semibold)
                if let project {
                    HStack(spacing: 5) {
                        ProjectTile(icon: project.icon, size: 20)
                        Text([project.name, task.priority == .noPriority ? nil : (task.priority == .urgent ? task.priority.title : String(localized: "\(task.priority.title) priority"))]
                            .compactMap(\.self).joined(separator: ", "))
                    }
                    .opacity(0.92)
                }
            }
            .font(.system(size: isNarrow ? 14 : 15.5))
            FlowLayout(spacing: 10) {
                Button("Open") { model.openBeside(task) }
                    .buttonStyle(FieldButtonStyle(color: color, isFilled: true))
                Button("Mark as Done") { finishTask(task) }
                .buttonStyle(FieldButtonStyle(color: color))
                if candidates.count > 1 {
                    Button("Not Now") {
                        withAnimation(.snappy(duration: 0.3)) { skipped += 1 }
                    }
                    .buttonStyle(FieldButtonStyle(color: color))
                }
            }
        }
        .padding(.horizontal, isRounded ? gutter - 14 : gutter)
        .padding(.top, isRounded ? 34 : 44)
        .padding(.bottom, 32)
        .frame(maxWidth: .infinity, alignment: .leading)
        .homeField(color, in: RoundedRectangle(cornerRadius: isRounded ? 24 : 0, style: .continuous))
        .padding([.horizontal, .top], isRounded ? 14 : 0)
        .contextMenu { HomeTaskMenu(model: model, task: task) }
        .id(task.id)
        .transition(.opacity)
    }

    private var caughtUp: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(Self.date).font(.system(size: 16, weight: .medium)).foregroundStyle(.secondary)
            Text("You're all caught up.").font(.system(size: isNarrow ? 34 : 52, weight: .bold)).tracking(-1)
            Text("No project has open work.").font(.system(size: 16)).foregroundStyle(.secondary)
            Button("New Work Item") { model.beginNewTask() }
                .glassButton(prominent: true)
                .controlSize(.large)
        }
        .padding(.horizontal, gutter)
        .padding(.top, 56)
    }

    private var after: some View {
        let rest = agenda.queue.filter { $0.id != first?.id }
        let started = rest.filter { task in agenda.started.contains { $0.id == task.id } }
        let then = rest.filter { task in !agenda.started.contains { $0.id == task.id } }
        let main = VStack(alignment: .leading, spacing: 6) {
            if !then.isEmpty {
                Text("After that").font(.system(size: 17, weight: .semibold)).padding(.bottom, 4)
                HomeList(tasks: then, limit: 5) { task in
                    let isLate = agenda.late.contains { $0.id == task.id }
                    let agent = HomeAgenda.agentNote(task)
                    HomeRow(model: model, task: task, circle: isLate ? .red : .secondary, note: agent ?? HomeAgenda.dueNote(task),
                            noteColor: agent != nil ? accent : isLate ? .red : .secondary, showsProjectName: size.width > 900,
                            showsProject: model.homeFilter.projectID == nil)
                }
            }
        }
        let side = VStack(alignment: .leading, spacing: 6) {
            if !started.isEmpty {
                Text("In progress").font(.system(size: 17, weight: .semibold)).padding(.bottom, 4)
                HomeList(tasks: started, limit: 4) { task in
                    let agent = HomeAgenda.agentNote(task)
                    HomeRow(model: model, task: task, circle: agent == nil ? .orange : accent, note: agent,
                            noteColor: accent, showsProjectName: false, showsProject: model.homeFilter.projectID == nil)
                }
            }
        }
        return Group {
            if size.width < 860 || then.isEmpty {
                VStack(alignment: .leading, spacing: 28) { main; side }
            } else {
                HStack(alignment: .top, spacing: 56) {
                    main
                    if !started.isEmpty { side.frame(width: min(340, size.width * 0.3)) }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A button on a field of color: white with the field's color in its words, or only an outline.
private struct FieldButtonStyle: ButtonStyle {
    let color: Color
    var isFilled = false
    @Environment(\.self) private var environment

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 14, weight: .semibold))
            .foregroundStyle(isFilled ? FieldColor(color, in: environment).base : .white)
            .padding(.horizontal, 18)
            .frame(height: 36)
            .background {
                if isFilled { Capsule().fill(.white) } else { Capsule().strokeBorder(.white.opacity(0.7), lineWidth: 1.2) }
            }
            .contentShape(Capsule())
            .opacity(configuration.isPressed ? 0.75 : 1)
            .focusEffectDisabled()
    }
}
