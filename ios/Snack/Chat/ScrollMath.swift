import CoreGraphics

/// Positions in the transcript, whose row heights are all known. The app never
/// has to guess, so the text on screen stays put when rows come and go.
struct RowPositions {
    private(set) var tops: [CGFloat] = [0]
    var count: Int { tops.count - 1 }
    /// Space below the last row.
    let foot: CGFloat
    /// The height of all rows and the space below.
    var total: CGFloat { tops[tops.count - 1] + foot }

    init(heights: [CGFloat] = [], foot: CGFloat = 0) {
        self.foot = foot
        tops.reserveCapacity(heights.count + 1)
        for height in heights { tops.append(tops[tops.count - 1] + height) }
    }

    func height(_ row: Int) -> CGFloat { tops[row + 1] - tops[row] }

    /// The row at `y`, or the nearest one.
    func row(at y: CGFloat) -> Int? {
        guard count > 0 else { return nil }
        var (low, high) = (0, count - 1)
        while low < high {
            let middle = (low + high + 1) / 2
            if tops[middle] <= y { low = middle } else { high = middle - 1 }
        }
        return low
    }

    /// The rows that touch the range.
    func rows(from start: CGFloat, to end: CGFloat) -> Range<Int> {
        guard let first = row(at: start), let last = row(at: end), end > 0, start < total else { return 0..<0 }
        return first..<last + 1
    }

    /// Space above the first row: a short conversation sits at the bottom.
    func lead(in height: CGFloat) -> CGFloat { max(0, height - total) }

    /// The scroll offset that shows the end.
    func end(in height: CGFloat) -> CGFloat { max(0, total - height) }

    func clamp(_ offset: CGFloat, in height: CGFloat) -> CGFloat { min(max(0, offset), end(in: height)) }
}

/// A row on screen and where it was, to find the same place again.
struct ScrollAnchor: Equatable {
    /// The visible rows, best first, and how far their lower edges are from the
    /// screen's top. The upper edge moves when a message gets or loses its
    /// name, or an image above the text on screen appears.
    var rows: [(key: String, distance: CGFloat)] = []

    static func == (a: Self, b: Self) -> Bool { a.rows.elementsEqual(b.rows, by: ==) }

    /// `loose` rows are used last. A day or the loading mark keeps its key but
    /// not its place when older messages arrive below it.
    init(keys: [String], positions: RowPositions, offset: CGFloat, height: CGFloat, loose: (Int) -> Bool = { _ in false }) {
        let lead = positions.lead(in: height)
        var last: [(key: String, distance: CGFloat)] = []
        for row in positions.rows(from: offset - lead, to: offset - lead + height) where row < keys.count {
            rows.append((keys[row], positions.tops[row + 1] + lead - offset))
            if loose(row) { last.append(rows.removeLast()) }
        }
        rows += last
    }

    /// The offset that puts the first surviving row back in its place.
    func offset(keys: [String: Int], positions: RowPositions, height: CGFloat) -> CGFloat? {
        for (key, distance) in rows {
            if let row = keys[key], row < positions.count { return positions.clamp(positions.tops[row + 1] + positions.lead(in: height) - distance, in: height) }
        }
        return nil
    }
}
