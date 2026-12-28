import UIKit

/// Fonts and distances for one width and text size.
@MainActor struct Metrics: Equatable {
    let width: CGFloat
    /// How much farther a highlight goes on each side.
    let sides: UIEdgeInsets
    let category: UIContentSizeCategory
    let body: UIFont
    let name: UIFont
    let small: UIFont
    let avatar: CGFloat
    let margin: CGFloat = 14

    init(width: CGFloat, sides: UIEdgeInsets, traits: UITraitCollection) {
        self.width = width
        self.sides = sides
        category = traits.preferredContentSizeCategory
        body = .preferredFont(forTextStyle: .body, compatibleWith: traits)
        name = UIFontMetrics(forTextStyle: .body).scaledFont(for: .systemFont(ofSize: 16, weight: .semibold), compatibleWith: traits)
        small = .preferredFont(forTextStyle: .caption1, compatibleWith: traits)
        avatar = category.isAccessibilityCategory ? 52 : 40
    }

    nonisolated static func == (a: Self, b: Self) -> Bool { a.width == b.width && a.sides == b.sides && a.category == b.category }

    /// Where the text starts, beside the avatar.
    var textX: CGFloat { margin + avatar + 12 }
    var textWidth: CGFloat { max(40, width - textX - margin) }

    func text(of row: Row) -> NSAttributedString {
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byWordWrapping
        // The direction follows each text, not the phone's language.
        style.baseWritingDirection = .natural
        let color = row.service ? Palette.muted : Palette.text
        let text = NSMutableAttributedString(string: row.text, attributes: [.font: body, .foregroundColor: color, .paragraphStyle: style])
        for link in row.links { text.addAttributes([.foregroundColor: Palette.accent, .underlineStyle: NSUnderlineStyle.single.rawValue], range: link) }
        for mention in row.mentions {
            text.addAttributes([.foregroundColor: Palette.away, .backgroundColor: Palette.warning.withAlphaComponent(0.25)], range: mention)
        }
        return text
    }
}

/// Where the parts of a row go. The height is exact, so the transcript can
/// place every row without drawing it.
@MainActor struct RowLayout {
    var height: CGFloat = 0
    var avatar = CGRect.zero
    var name = CGRect.zero
    var body = CGRect.zero
    var more: CGRect?
    var images: [CGRect] = []
    var badge: CGRect?
    /// Where a highlight starts, as far above the name as it ends below the text.
    var highlight: CGFloat = 0

    init(_ row: Row, _ metrics: Metrics, text: TextLayout?) {
        guard row.kind == .message else {
            height = ceil(metrics.small.lineHeight) + (row.kind == .event ? 8 : 24)
            return
        }
        let x = metrics.textX
        var y: CGFloat = 2
        if row.head {
            y = 12
            highlight = 6
            avatar = CGRect(x: metrics.margin, y: y + 2, width: metrics.avatar, height: metrics.avatar)
            name = CGRect(x: x, y: y, width: metrics.textWidth, height: ceil(metrics.name.lineHeight))
            y = name.maxY + 1
        }
        // A message that is only a link to a shown image needs no text.
        if let text {
            body = CGRect(x: x, y: y, width: metrics.textWidth, height: text.size.height)
            y = body.maxY
            if text.isCut {
                let line = CGRect(x: x, y: y, width: metrics.textWidth, height: max(32, ceil(metrics.small.lineHeight) + 12))
                more = line
                y = line.maxY
            }
        }
        for image in row.images {
            let size = Self.fit(width: image.width, height: image.height, into: metrics.textWidth)
            images.append(CGRect(origin: CGPoint(x: x, y: y + 6), size: size))
            y += 6 + size.height
        }
        if !row.images.isEmpty { y += 4 }
        if row.badge != nil {
            let line = CGRect(x: x, y: y + 2, width: metrics.textWidth, height: ceil(metrics.small.lineHeight))
            badge = line
            y = line.maxY
        }
        height = ceil(y + 2)
        if row.head { height = max(height, avatar.maxY + 2) }
        if row.head, row.mention { height += 4 }
    }

    /// The size of an image in the transcript: whole, not enlarged, and never
    /// so thin that it cannot be tapped.
    nonisolated static func fit(width: Int, height: Int, into available: CGFloat) -> CGSize {
        guard width > 0, height > 0 else { return CGSize(width: 44, height: 44) }
        let (width, height) = (CGFloat(width), CGFloat(height))
        let scale = min(1, min(available, 340) / width, 320 / height)
        return CGSize(width: min(available, max(44, floor(width * scale))), height: max(44, floor(height * scale)))
    }
}

extension Row {
    /// The link at a place in the text.
    func link(at character: Int) -> String? {
        links.first { NSLocationInRange(character, $0) }.map { (text as NSString).substring(with: $0) }
    }

    var linkTexts: [String] { links.map { (text as NSString).substring(with: $0) } }

    /// Whether the message is nothing but a link whose image is shown.
    var isOnlyImage: Bool {
        images.count == 1 && images[0].url == text.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}
