import Foundation
import OpenBoardCore
import SwiftUI

extension TaskStatus {
    static let boardKinds: [TaskStatus] = [.todo, .doing, .done]

    var title: String {
        switch self {
        case .backlog: String(localized: "Backlog")
        case .todo: String(localized: "To Do")
        case .doing: String(localized: "In Progress")
        case .done: String(localized: "Done")
        }
    }

    var symbol: String {
        switch self {
        case .backlog: "circle.dashed"
        case .todo: "circle"
        case .doing: "circle.lefthalf.filled"
        case .done: "checkmark.circle.fill"
        }
    }

    var color: Color {
        switch self {
        case .backlog, .todo: .secondary
        case .doing: .orange
        case .done: .green
        }
    }
}

extension Error {
    var userMessage: String {
        guard let error = self as? CoreError else { return localizedDescription }
        return switch error {
        case .Storage(let message), .InvalidInput(let message), .Import(let message): message
        case .NotFound: String(localized: "That item no longer exists.")
        }
    }
}

/// Due dates cross into Rust as `YYYY-MM-DD` strings in the user's time zone.
enum Day {
    private static let formatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = .current
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }()

    static var today: String {
        string(from: .now)
    }

    static func string(from date: Date) -> String {
        formatter.string(from: date)
    }

    static func date(from string: String?) -> Date? {
        string.flatMap(formatter.date(from:))
    }

    static func string(daysFromToday offset: Int) -> String {
        string(from: Calendar.current.date(byAdding: .day, value: offset, to: .now) ?? .now)
    }

    /// The last day of the week that holds `date`, by the person's calendar: Sunday where weeks start
    /// on Monday, Saturday where they start on Sunday.
    static func endOfWeek(containing date: Date = .now, calendar: Calendar = .current) -> String {
        guard let week = calendar.dateInterval(of: .weekOfYear, for: date),
              let lastDay = calendar.date(byAdding: .day, value: -1, to: week.end)
        else { return string(from: date) }
        return string(from: lastDay)
    }

    static func label(for day: String) -> String {
        switch day {
        case today: return String(localized: "Today")
        case string(daysFromToday: 1): return String(localized: "Tomorrow")
        case string(daysFromToday: -1): return String(localized: "Yesterday")
        default:
            guard let date = date(from: day) else { return day }
            let sameYear = Calendar.current.isDate(date, equalTo: .now, toGranularity: .year)
            return sameYear
                ? date.formatted(.dateTime.month(.abbreviated).day())
                : date.formatted(.dateTime.month(.abbreviated).day().year())
        }
    }

    static func isOverdue(_ day: String) -> Bool {
        day < today
    }
}

func counted(_ count: UInt32, _ noun: String) -> String {
    "\(count) \(noun)\(count == 1 ? "" : "s")"
}
