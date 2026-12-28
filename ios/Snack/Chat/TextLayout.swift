import UIKit

/// A laid out text: its size is known before it is shown, it draws itself and
/// it knows which character is where.
@MainActor final class TextLayout {
    /// Longer messages are cut and open in a view of their own. One drawing as
    /// tall as a book would need far too much memory.
    static let lineLimit = 60

    private let storage: NSTextStorage
    private let manager = NSLayoutManager()
    private let container: NSTextContainer
    let size: CGSize
    let isCut: Bool

    init(_ text: NSAttributedString, width: CGFloat) {
        storage = NSTextStorage(attributedString: text)
        container = NSTextContainer(size: CGSize(width: max(1, width), height: .greatestFiniteMagnitude))
        container.lineFragmentPadding = 0
        container.maximumNumberOfLines = Self.lineLimit
        container.lineBreakMode = .byTruncatingTail
        manager.addTextContainer(container)
        storage.addLayoutManager(manager)
        manager.ensureLayout(for: container)
        let used = manager.usedRect(for: container)
        size = CGSize(width: ceil(used.maxX), height: ceil(used.maxY))
        let shown = manager.glyphRange(for: container)
        var cut = NSMaxRange(shown) < manager.numberOfGlyphs
        if !cut, shown.length > 0 {
            cut = manager.truncatedGlyphRange(inLineFragmentForGlyphAt: NSMaxRange(shown) - 1).location != NSNotFound
        }
        isCut = cut
    }

    func draw(at point: CGPoint) {
        let glyphs = manager.glyphRange(for: container)
        manager.drawBackground(forGlyphRange: glyphs, at: point)
        manager.drawGlyphs(forGlyphRange: glyphs, at: point)
    }

    /// The character at a point, or nil beside the text.
    func character(at point: CGPoint) -> Int? {
        guard storage.length > 0 else { return nil }
        let glyph = manager.glyphIndex(for: point, in: container)
        let bounds = manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
        guard bounds.insetBy(dx: -4, dy: -4).contains(point) else { return nil }
        return manager.characterIndexForGlyph(at: glyph)
    }
}

/// Draws a `TextLayout`.
final class TextLayoutView: UIView {
    var layout: TextLayout? { didSet { if layout !== oldValue { setNeedsDisplay() } } }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        backgroundColor = .clear
        contentMode = .redraw
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not used") }

    override func draw(_ rect: CGRect) { layout?.draw(at: .zero) }
}
