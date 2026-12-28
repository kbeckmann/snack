import CoreGraphics

/// Where the three panels are: conversations on the left, the chat in the
/// middle, people on the right. On a narrow screen the chat covers both and
/// slides aside; wide screens have room to show them beside it.
struct PanelLayout: Equatable {
    enum Place { case left, center, right }

    var size = CGSize.zero
    /// Only rooms have a list of people.
    var hasRight = false
    /// Space for the camera beside the screen. Panels are wider by it.
    var leftInset: CGFloat = 0
    var rightInset: CGFloat = 0

    var leftPinned: Bool { size.width >= 700 }
    var rightPinned: Bool { hasRight && size.width >= 1000 }
    var leftWidth: CGFloat { leftInset + (leftPinned ? 300 : min(340, max(0, size.width - leftInset - 56))) }
    var rightWidth: CGFloat { rightInset + (rightPinned ? 260 : min(320, max(0, size.width - rightInset - 72))) }

    /// How far the chat has moved when a panel is fully open.
    func offset(at place: Place) -> CGFloat {
        switch place {
        case .left: leftPinned ? 0 : leftWidth
        case .center: 0
        case .right: hasRight && !rightPinned ? -rightWidth : 0
        }
    }

    /// The nearest place this layout has: pinned panels are always open.
    func valid(_ place: Place) -> Place { offset(at: place) == 0 ? .center : place }

    /// The offset while dragging from `place`. A drag goes one place at most,
    /// so closing one panel does not open the other.
    func drag(from place: Place, by distance: CGFloat) -> CGFloat {
        let low = place == .left ? 0 : offset(at: .right)
        let high = place == .right ? 0 : offset(at: .left)
        return min(max(offset(at: place) + distance, low), high)
    }

    func canDrag(from place: Place, by distance: CGFloat) -> Bool { drag(from: place, by: distance) != offset(at: place) }

    /// Where a drag that ends at `offset` with `velocity` (points a second)
    /// comes to rest.
    func rest(from place: Place, at offset: CGFloat, velocity: CGFloat) -> Place {
        let target = drag(from: place, by: offset + velocity * 0.15 - self.offset(at: place))
        if target > 0, target > self.offset(at: .left) / 2 { return .left }
        if target < 0, target < self.offset(at: .right) / 2 { return .right }
        return .center
    }

    struct Frames: Equatable { var left, center, right: CGRect }

    func frames(offset moved: CGFloat) -> Frames {
        let height = size.height
        let start = leftPinned ? leftWidth : 0
        let end = rightPinned ? rightWidth : 0
        // The panels below follow the chat a little, for depth.
        let leftLag = leftPinned ? 0 : (offset(at: .left) - max(0, moved)) * 0.2
        let rightLag = rightPinned || !hasRight ? 0 : (min(0, moved) - offset(at: .right)) * 0.2
        return Frames(
            left: CGRect(x: -leftLag, y: 0, width: leftWidth, height: height),
            center: CGRect(x: start + moved, y: 0, width: max(0, size.width - start - end), height: height),
            right: CGRect(x: size.width - rightWidth + rightLag, y: 0, width: rightWidth, height: height)
        )
    }
}
