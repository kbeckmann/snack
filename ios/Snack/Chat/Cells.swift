import UIKit

/// What a message can ask for.
@MainActor protocol MessageActions: AnyObject {
    func openLink(_ link: String)
    func openImage(_ image: Row.Image)
    func imageMissing(_ image: Row.Image)
    func openText(of row: Row)
    func quote(_ row: Row)
    func copy(_ row: Row)
}

final class MessageCell: UICollectionViewCell, UIGestureRecognizerDelegate {
    private let highlight = UIView()
    private let avatar = UILabel()
    private let header = UILabel()
    private let body = TextLayoutView()
    private let badge = UILabel()
    private let more = UIButton(type: .system)
    private var pictures: [FileImageView] = []
    private var plays = false
    private(set) var row: Row?
    private weak var actions: MessageActions?
    private lazy var tap = UITapGestureRecognizer(target: self, action: #selector(tapped))

    override init(frame: CGRect) {
        super.init(frame: frame)
        avatar.textAlignment = .center
        avatar.textColor = .white
        avatar.clipsToBounds = true
        more.contentHorizontalAlignment = .leading
        more.setTitle("Show the whole message", for: .normal)
        more.addTarget(self, action: #selector(showWhole), for: .touchUpInside)
        for view in [highlight, avatar, header, body, badge, more] { contentView.addSubview(view) }
        tap.delegate = self
        contentView.addGestureRecognizer(tap)
        isAccessibilityElement = true
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not used") }

    override func prepareForReuse() {
        super.prepareForReuse()
        row = nil
        body.layout = nil
        for picture in pictures { picture.clear(); picture.isHidden = true }
    }

    /// Whether images may move: only on screen.
    func play(_ plays: Bool) {
        self.plays = plays
        for picture in pictures { picture.plays = plays }
    }

    func show(_ row: Row, _ layout: RowLayout, text: TextLayout?, _ metrics: Metrics, actions: MessageActions) {
        self.row = row
        self.actions = actions
        highlight.frame = CGRect(x: -metrics.sides.left, y: layout.highlight, width: metrics.sides.left + metrics.width + metrics.sides.right, height: layout.height - layout.highlight)
        highlight.backgroundColor = switch row.hit {
        case 2: Palette.currentMatch
        case 1: Palette.match
        default: row.mention ? Palette.mention : .clear
        }

        avatar.isHidden = !row.head
        header.isHidden = !row.head
        if row.head {
            avatar.frame = layout.avatar
            avatar.layer.cornerRadius = layout.avatar.width / 2
            avatar.font = .systemFont(ofSize: layout.avatar.width * 0.38, weight: .semibold)
            avatar.text = row.initials
            avatar.backgroundColor = Palette.avatar(row.color)
            header.frame = layout.name
            let line = NSMutableAttributedString(string: row.from, attributes: [.font: metrics.name, .foregroundColor: Palette.text])
            line.append(NSAttributedString(string: "  " + Times.clock(row.time), attributes: [.font: metrics.small, .foregroundColor: Palette.muted]))
            header.attributedText = line
            // The time gives way to a long name, not the other way round.
            header.lineBreakMode = .byTruncatingTail
        }
        body.isHidden = text == nil
        body.layout = text
        body.frame = layout.body
        // A message on its way is dimmed until it is sent.
        body.alpha = row.badge != nil && !row.failed ? 0.6 : 1

        more.isHidden = layout.more == nil
        if let frame = layout.more { more.frame = frame; more.titleLabel?.font = metrics.small }
        badge.isHidden = layout.badge == nil
        if let frame = layout.badge {
            badge.frame = frame
            badge.font = metrics.small
            badge.text = row.badge
            badge.textColor = row.failed ? Palette.dangerText : Palette.muted
        }
        showImages(row, layout)
        describe(row)
    }

    private func showImages(_ row: Row, _ layout: RowLayout) {
        while pictures.count < row.images.count {
            let picture = FileImageView()
            picture.contentMode = .scaleAspectFill
            picture.clipsToBounds = true
            picture.layer.cornerRadius = 8
            picture.backgroundColor = Palette.surface
            picture.plays = plays
            contentView.addSubview(picture)
            pictures.append(picture)
        }
        let scale = max(1, traitCollection.displayScale)
        for (index, picture) in pictures.enumerated() {
            picture.isHidden = index >= row.images.count
            guard index < row.images.count else { picture.clear(); continue }
            let (image, frame) = (row.images[index], layout.images[index])
            picture.frame = frame
            // Rounded up, so that a small change of width loads nothing new.
            let pixels = Int((max(frame.width, frame.height) * scale / 64).rounded(.up) * 64)
            picture.show(image.path, pixels: pixels) { [weak self] in self?.actions?.imageMissing(image) }
        }
    }

    private func describe(_ row: Row) {
        var parts = [row.from, row.isOnlyImage ? "" : row.text]
        if !row.images.isEmpty { parts.append(row.images.count == 1 ? "1 image" : "\(row.images.count) images") }
        if let badge = row.badge { parts.append(badge) }
        parts.append(Times.clock(row.time))
        accessibilityLabel = parts.filter { !$0.isEmpty }.joined(separator: ", ")
        var actions: [UIAccessibilityCustomAction] = []
        let shown = Set(row.images.map(\.url))
        for link in row.linkTexts where !shown.contains(link) {
            actions.append(UIAccessibilityCustomAction(name: "Open \(link)") { [weak self] _ in self?.actions?.openLink(link); return true })
        }
        for (index, image) in row.images.enumerated() {
            let name = row.images.count == 1 ? "Open image" : "Open image \(index + 1)"
            actions.append(UIAccessibilityCustomAction(name: name) { [weak self] _ in self?.actions?.openImage(image); return true })
        }
        actions.append(UIAccessibilityCustomAction(name: "Copy") { [weak self] _ in self?.actions?.copy(row); return true })
        if row.message > 0 { actions.append(UIAccessibilityCustomAction(name: "Quote") { [weak self] _ in self?.actions?.quote(row); return true }) }
        accessibilityCustomActions = actions
    }

    // The button handles its own touches.
    func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool { !(touch.view is UIControl) }

    @objc private func tapped() {
        if let image = image(at: tap.location(in: contentView)) { actions?.openImage(image) }
        else if let link = link(at: tap.location(in: contentView)) { actions?.openLink(link) }
        else { window?.endEditing(true) }
    }

    @objc private func showWhole() { if let row { actions?.openText(of: row) } }

    func image(at point: CGPoint) -> Row.Image? {
        guard let row, let index = pictures.firstIndex(where: { !$0.isHidden && $0.frame.contains(point) }), index < row.images.count else { return nil }
        return row.images[index]
    }

    func link(at point: CGPoint) -> String? {
        guard let row, !body.isHidden, let character = body.layout?.character(at: contentView.convert(point, to: body)) else { return nil }
        return row.link(at: character)
    }
}

/// A day, a divider, who came and went, or that more is being loaded.
final class LineCell: UICollectionViewCell {
    private let label = UILabel()
    private let before = UIView()
    private let after = UIView()
    private let spinner = UIActivityIndicatorView(style: .medium)

    override init(frame: CGRect) {
        super.init(frame: frame)
        for view in [before, after, label, spinner] { contentView.addSubview(view) }
        isAccessibilityElement = true
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not used") }

    private var kind = Row.Kind.event
    private var inset: CGFloat = 0

    func show(_ row: Row, _ metrics: Metrics) {
        kind = row.kind
        inset = row.kind == .event ? metrics.textX : metrics.margin
        let color = row.kind == .new ? Palette.dangerText : row.kind == .history ? Palette.accent : Palette.muted
        label.font = metrics.small
        label.textColor = color
        label.text = switch row.kind {
        case .day: Times.day(row.time)
        case .older: nil
        default: row.text
        }
        accessibilityLabel = row.kind == .older ? "Earlier messages are being loaded" : label.text
        accessibilityTraits = row.kind == .event ? .staticText : .header
        for line in [before, after] {
            line.isHidden = row.kind == .event || row.kind == .older
            line.backgroundColor = row.kind == .day ? Palette.border : color
        }
        if row.kind == .older { spinner.startAnimating() } else { spinner.stopAnimating() }
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let area = contentView.bounds.insetBy(dx: inset, dy: 0)
        spinner.center = CGPoint(x: contentView.bounds.midX, y: contentView.bounds.midY)
        let width = min(ceil(label.intrinsicContentSize.width), area.width)
        if kind == .event {
            label.frame = CGRect(x: inset, y: 0, width: max(0, contentView.bounds.width - inset - 14), height: area.height)
            return
        }
        label.frame = CGRect(x: area.midX - width / 2, y: 0, width: width, height: area.height)
        let line = max(0, (area.width - width) / 2 - 10)
        before.frame = CGRect(x: area.minX, y: area.midY, width: line, height: 1)
        after.frame = CGRect(x: area.maxX - line, y: area.midY, width: line, height: 1)
    }
}
