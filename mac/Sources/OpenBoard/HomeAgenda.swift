import Foundation
import OpenBoardCore

/// The open work of every project, sorted for Home. Each work item is in one group only: the first that fits.
struct HomeAgenda {
    /// Past its due date.
    private(set) var late: [TaskItem] = []
    private(set) var today: [TaskItem] = []
    /// Coming up: due in the six days after today.
    private(set) var comingUp: [TaskItem] = []
    /// In progress, with no due date before then.
    private(set) var started: [TaskItem] = []
    /// What to pick up after that: To Do items with no due date before then, a project at a time.
    private(set) var next: [TaskItem] = []
    /// Finished today, the latest first.
    private(set) var finishedToday: [TaskItem] = []
    /// Open work items per project, whatever the filter.
    private(set) var openCounts: [String: Int] = [:]

    init(tasks: [TaskItem], projectIDs: [String], day: String = Day.today, horizon: String = Day.string(daysFromToday: 6)) {
        let order = Dictionary(uniqueKeysWithValues: projectIDs.enumerated().map { ($0.element, $0.offset) })
        func rank(_ task: TaskItem) -> (Int, Int, Int64) {
            (Priority.all.firstIndex(of: task.priority) ?? Priority.all.count, order[task.projectId] ?? .max, task.sortOrder)
        }
        let open = tasks.filter { $0.status != .done }
        let ranked = open.sorted { rank($0) < rank($1) }
        // A stable order by date keeps the ranking among items due the same day.
        let dated = ranked.filter { $0.dueDate != nil }.enumerated()
            .sorted { ($0.element.dueDate ?? "", $0.offset) < ($1.element.dueDate ?? "", $1.offset) }.map(\.element)
        late = dated.filter { ($0.dueDate ?? "") < day }
        today = dated.filter { $0.dueDate == day }
        comingUp = dated.filter { ($0.dueDate ?? "") > day && ($0.dueDate ?? "") <= horizon }
        let placed = Set((late + today + comingUp).map(\.id))
        let rest = ranked.filter { !placed.contains($0.id) }
        started = rest.filter { $0.status == .doing }
        var waiting = Dictionary(grouping: rest.filter { $0.status == .todo }, by: \.projectId)
        while !waiting.isEmpty {
            let round = projectIDs.compactMap { waiting[$0]?.first }
            guard !round.isEmpty else { break }
            next += round.sorted { rank($0) < rank($1) }
            for task in round {
                waiting[task.projectId]?.removeFirst()
                if waiting[task.projectId]?.isEmpty == true { waiting[task.projectId] = nil }
            }
        }
        openCounts = Dictionary(grouping: open, by: \.projectId).mapValues(\.count)
        if let start = Day.date(from: day).map({ Int64($0.timeIntervalSince1970 * 1000) }) {
            finishedToday = tasks.filter { $0.status == .done && ($0.completedAt ?? 0) >= start }
                .sorted { ($0.completedAt ?? 0) > ($1.completedAt ?? 0) }
        }
    }

    init(_ model: AppModel) {
        let all = model.tasks, filter = model.homeFilter, blocked = model.blockedTaskIDs
        self.init(tasks: filter.isActive ? all.filter { filter.matches($0, blocked: blocked) } : all, projectIDs: model.projects.map(\.id))
        if filter.isActive {
            openCounts = Dictionary(grouping: all.filter { $0.status != .done }, by: \.projectId).mapValues(\.count)
        }
    }

    /// All of it, in the order to do it.
    var queue: [TaskItem] { late + today + started + comingUp + next }

    /// "One thing is late and two are due today. Claude is working on “Write the About page”."
    var summary: String {
        let dates = switch (late.count, today.count) {
        case (0, 0) where queue.isEmpty: String(localized: "Nothing is left to do.")
        case (0, 0) where !started.isEmpty:
            String(localized: "Nothing is due today, and \(Self.things(started.count).prefix(1).lowercased())\(Self.things(started.count).dropFirst()) in progress.")
        case (0, 0): String(localized: "Nothing is late and nothing is due today.")
        case (0, let due): String(localized: "\(Self.things(due)) due today.")
        case (let late, 0): String(localized: "\(Self.things(late)) late, and nothing is due today.")
        case (let late, let due): due == 1 ? String(localized: "\(Self.things(late)) late and one is due today.")
                : String(localized: "\(Self.things(late)) late and \(Self.count(due)) are due today.")
        }
        let held = queue.filter { $0.agentSession == .working }
        guard let first = held.first else { return dates }
        return dates + (held.count == 1
            ? String(localized: " \(Self.name(ofAgentOn: first)) is working on “\(first.title)”.")
            : String(localized: " Agents are working on \(Self.count(held.count)) things."))
    }

    private static func things(_ count: Int) -> String {
        let words = count == 1 ? String(localized: "one thing is") : String(localized: "\(self.count(count)) things are")
        return words.prefix(1).uppercased() + words.dropFirst()
    }

    static func count(_ count: Int) -> String {
        let words = [String(localized: "no"), String(localized: "one"), String(localized: "two"), String(localized: "three"), String(localized: "four"), String(localized: "five"), String(localized: "six"), String(localized: "seven"), String(localized: "eight"), String(localized: "nine"), String(localized: "ten")]
        return words.indices.contains(count) ? words[count] : "\(count)"
    }

    static func name(ofAgentOn task: TaskItem) -> String {
        task.agent.isEmpty ? String(localized: "An agent") : task.agent.prefix(1).uppercased() + task.agent.dropFirst()
    }

    /// Who holds it, in a few words; `nil` when nobody does.
    static func agentNote(_ task: TaskItem) -> String? {
        switch task.agentSession {
        case .working: String(localized: "\(name(ofAgentOn: task)) is on it")
        case .blocked: String(localized: "\(name(ofAgentOn: task)) is stuck")
        default: nil
        }
    }

    /// When it is due, in words that fit its group: "since Friday", "tomorrow", "Wednesday", "12 Jan".
    static func dueNote(_ task: TaskItem) -> String? {
        guard let due = task.dueDate, let date = Day.date(from: due) else { return nil }
        if due == Day.today { return String(localized: "today") }
        if due == Day.string(daysFromToday: 1) { return String(localized: "tomorrow") }
        if due == Day.string(daysFromToday: -1) { return String(localized: "since yesterday") }
        let weekday = date.formatted(.dateTime.weekday(.wide))
        if due < Day.today { return String(localized: "since ") + (due > Day.string(daysFromToday: -7) ? weekday : Day.label(for: due)) }
        return due <= Day.string(daysFromToday: 6) ? weekday : Day.label(for: due)
    }
}
