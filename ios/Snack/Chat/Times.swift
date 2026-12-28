import Foundation

/// Dates and times in the phone's language and time zone.
@MainActor enum Times {
    private static var clock = make(.none, .short)
    private static var day = make(.full, .none)
    private static var short = make(.short, .none)

    private static func make(_ date: DateFormatter.Style, _ time: DateFormatter.Style) -> DateFormatter {
        let formatter = DateFormatter()
        formatter.dateStyle = date
        formatter.timeStyle = time
        formatter.doesRelativeDateFormatting = time == .none
        return formatter
    }

    static func reset() { (clock, day, short) = (make(.none, .short), make(.full, .none), make(.short, .none)) }

    private static func date(_ ms: Int) -> Date { Date(timeIntervalSince1970: Double(ms) / 1000) }

    static func clock(_ ms: Int) -> String { clock.string(from: date(ms)) }
    /// "Today", "Yesterday" or the full date.
    static func day(_ ms: Int) -> String { day.string(from: date(ms)) }
    /// The time today, the day before that.
    static func recent(_ ms: Int) -> String {
        Calendar.current.isDateInToday(date(ms)) ? clock(ms) : short.string(from: date(ms))
    }
}
