import XCTest
@testable import OpenBoard

@MainActor
final class DayTests: XCTestCase {
    private func calendar(firstWeekday: Int) -> Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        calendar.firstWeekday = firstWeekday
        return calendar
    }

    private func noon(_ year: Int, _ month: Int, _ day: Int, in calendar: Calendar) -> Date {
        calendar.date(from: DateComponents(year: year, month: month, day: day, hour: 12))!
    }

    func testWeekEndsOnSundayWhereWeeksStartOnMonday() {
        let monday = calendar(firstWeekday: 2)
        // Saturday, Sunday, and Monday of the week of 21 December 2026.
        XCTAssertEqual(Day.endOfWeek(containing: noon(2026, 12, 19, in: monday), calendar: monday), "2026-12-20")
        XCTAssertEqual(Day.endOfWeek(containing: noon(2026, 12, 20, in: monday), calendar: monday), "2026-12-20")
        XCTAssertEqual(Day.endOfWeek(containing: noon(2026, 12, 21, in: monday), calendar: monday), "2026-12-27")
    }

    func testWeekEndsOnSaturdayWhereWeeksStartOnSunday() {
        let sunday = calendar(firstWeekday: 1)
        XCTAssertEqual(Day.endOfWeek(containing: noon(2026, 12, 19, in: sunday), calendar: sunday), "2026-12-19")
        XCTAssertEqual(Day.endOfWeek(containing: noon(2026, 12, 20, in: sunday), calendar: sunday), "2026-12-26")
    }

    func testWeekCanEndInTheNextYear() {
        let monday = calendar(firstWeekday: 2)
        XCTAssertEqual(Day.endOfWeek(containing: noon(2026, 12, 30, in: monday), calendar: monday), "2027-01-03")
    }
}
