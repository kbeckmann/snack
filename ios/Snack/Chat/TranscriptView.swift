import UIKit

/// Places rows whose heights are known.
final class TranscriptLayout: UICollectionViewLayout {
    var positions = RowPositions() { didSet { invalidateLayout() } }

    /// Rows keep clear of the camera; their highlights do not.
    var sides = UIEdgeInsets.zero { didSet { if sides != oldValue { invalidateLayout() } } }

    private var space: CGSize { collectionView?.bounds.size ?? .zero }

    override var collectionViewContentSize: CGSize { CGSize(width: space.width, height: max(positions.total, space.height)) }

    override func layoutAttributesForItem(at path: IndexPath) -> UICollectionViewLayoutAttributes? {
        guard path.item < positions.count else { return nil }
        let attributes = UICollectionViewLayoutAttributes(forCellWith: path)
        attributes.frame = CGRect(x: sides.left, y: positions.tops[path.item] + positions.lead(in: space.height), width: max(0, space.width - sides.left - sides.right), height: positions.height(path.item))
        return attributes
    }

    override func layoutAttributesForElements(in rect: CGRect) -> [UICollectionViewLayoutAttributes]? {
        let lead = positions.lead(in: space.height)
        let items = collectionView?.numberOfSections == 1 ? collectionView?.numberOfItems(inSection: 0) ?? 0 : 0
        return positions.rows(from: rect.minY - lead, to: rect.maxY - lead).filter { $0 < items }
            .compactMap { layoutAttributesForItem(at: IndexPath(item: $0, section: 0)) }
    }

    override func shouldInvalidateLayout(forBoundsChange bounds: CGRect) -> Bool { bounds.size != space }
}

/// The messages. It follows the newest one while that is on screen, and keeps
/// what is being read in place otherwise.
final class TranscriptView: UIView, UICollectionViewDelegate {
    var onScroll: (_ bottom: Bool, _ top: Bool) -> Void = { _, _ in }
    var menu: (Row, _ link: String?, _ image: Row.Image?) -> UIMenu? = { _, _, _ in nil }
    weak var actions: MessageActions?

    /// Space for the camera beside the messages.
    var sides = UIEdgeInsets.zero {
        didSet {
            guard sides != oldValue else { return }
            layout.sides = sides
            list.verticalScrollIndicatorInsets = UIEdgeInsets(top: 0, left: 0, bottom: 0, right: sides.right)
            setNeedsLayout()
        }
    }

    let list: UICollectionView
    private let layout = TranscriptLayout()
    private let jump = UIButton(configuration: .filled())
    private var source: UICollectionViewDiffableDataSource<Int, String>!

    private var rows: [Row] = []
    private var places: [String: Int] = [:]
    private var metrics: Metrics?
    private var heights: [String: CGFloat] = [:]
    /// Laid out texts, for the rows around the screen only.
    private let texts = NSCache<NSString, TextLayout>()
    private var follows = true
    private var updating = false
    private var height: CGFloat = 0
    private var reported: (bottom: Bool, top: Bool)?

    override init(frame: CGRect) {
        list = UICollectionView(frame: frame, collectionViewLayout: layout)
        super.init(frame: frame)
        texts.countLimit = 150
        list.backgroundColor = Palette.window
        list.alwaysBounceVertical = true
        list.keyboardDismissMode = .interactive
        list.contentInsetAdjustmentBehavior = .never
        list.indicatorStyle = .white
        list.allowsSelection = false
        list.delegate = self
        addSubview(list)

        let message = UICollectionView.CellRegistration<MessageCell, String> { [weak self] cell, _, key in self?.fill(cell, key) }
        let line = UICollectionView.CellRegistration<LineCell, String> { [weak self] cell, _, key in
            guard let self, let row = self.row(key), let metrics = self.metrics else { return }
            cell.show(row, metrics)
        }
        source = UICollectionViewDiffableDataSource(collectionView: list) { [weak self] list, path, key in
            self?.row(key)?.kind == .message
                ? list.dequeueConfiguredReusableCell(using: message, for: path, item: key)
                : list.dequeueConfiguredReusableCell(using: line, for: path, item: key)
        }

        jump.configuration?.image = UIImage(systemName: "chevron.down")
        jump.configuration?.preferredSymbolConfigurationForImage = .init(pointSize: 17, weight: .medium)
        jump.configuration?.cornerStyle = .capsule
        jump.configuration?.baseBackgroundColor = Palette.raised
        jump.configuration?.baseForegroundColor = Palette.text
        jump.accessibilityLabel = "Go to the newest message"
        jump.isHidden = true
        jump.addAction(UIAction { [weak self] _ in self?.scrollToEnd(animated: true) }, for: .primaryActionTriggered)
        addSubview(jump)

        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (view: TranscriptView, _) in view.measure() }
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not used") }

    // MARK: Content

    private func row(_ key: String) -> Row? { places[key].map { rows[$0] } }

    /// Shows a conversation from its end.
    func reset() {
        follows = true
        reported = nil
        show([])
    }

    func show(_ new: [Row]) {
        let old = rows
        let anchor = follows ? nil : currentAnchor()
        let before = places
        rows = new
        places = Dictionary(new.enumerated().map { ($1.key, $0) }, uniquingKeysWith: { first, _ in first })
        var changed: [String] = []
        for row in new {
            guard let index = before[row.key], old[index] != row else { continue }
            changed.append(row.key)
            heights[row.key] = nil
            texts.removeObject(forKey: row.key as NSString)
        }
        for row in old where places[row.key] == nil {
            heights[row.key] = nil
            texts.removeObject(forKey: row.key as NSString)
        }
        guard metrics != nil else { return }

        updating = true
        layout.positions = RowPositions(heights: new.map(rowHeight), foot: 8)
        var snapshot = NSDiffableDataSourceSnapshot<Int, String>()
        snapshot.appendSections([0])
        // The engine's keys are unique; two alike would end the app.
        snapshot.appendItems(places.count == new.count ? new.map(\.key) : places.sorted { $0.value < $1.value }.map(\.key))
        // A row that became another kind of row needs another cell.
        let (same, other) = (changed.filter { old[before[$0]!].kind == row($0)?.kind }, changed.filter { old[before[$0]!].kind != row($0)?.kind })
        snapshot.reconfigureItems(same)
        snapshot.reloadItems(other)
        UIView.performWithoutAnimation {
            source.apply(snapshot, animatingDifferences: false)
            list.layoutIfNeeded()
            restore(anchor)
        }
        updating = false
        report()
    }

    private func rowHeight(_ row: Row) -> CGFloat {
        if let height = heights[row.key] { return height }
        guard let metrics else { return 0 }
        let height = RowLayout(row, metrics, text: text(row, metrics)).height
        heights[row.key] = height
        return height
    }

    private func text(_ row: Row, _ metrics: Metrics) -> TextLayout? {
        guard row.kind == .message, !row.isOnlyImage else { return nil }
        if let text = texts.object(forKey: row.key as NSString) { return text }
        let text = TextLayout(metrics.text(of: row), width: metrics.textWidth)
        texts.setObject(text, forKey: row.key as NSString)
        return text
    }

    private func fill(_ cell: MessageCell, _ key: String) {
        guard let row = row(key), let metrics, let actions else { return }
        let text = text(row, metrics)
        cell.show(row, RowLayout(row, metrics, text: text), text: text, metrics, actions: actions)
    }

    /// Forgets all heights, after the width or the text size changed.
    private func measure() {
        guard bounds.width > 0 else { return }
        let new = Metrics(width: bounds.width - sides.left - sides.right, sides: sides, traits: traitCollection)
        guard new != metrics else { return }
        let anchor = follows || metrics == nil ? nil : currentAnchor()
        metrics = new
        heights = [:]
        texts.removeAllObjects()
        updating = true
        layout.positions = RowPositions(heights: rows.map(rowHeight), foot: 8)
        var snapshot = NSDiffableDataSourceSnapshot<Int, String>()
        snapshot.appendSections([0])
        snapshot.appendItems(places.sorted { $0.value < $1.value }.map(\.key))
        UIView.performWithoutAnimation {
            source.applySnapshotUsingReloadData(snapshot)
            list.layoutIfNeeded()
            restore(anchor)
        }
        updating = false
        report()
    }

    func timesChanged() {
        var snapshot = source.snapshot()
        snapshot.reconfigureItems(snapshot.itemIdentifiers)
        source.apply(snapshot, animatingDifferences: false)
    }

    // MARK: Position

    override func layoutSubviews() {
        super.layoutSubviews()
        let old = height
        height = bounds.height
        // Only what changed here counts as scrolling, not what follows from it.
        updating = true
        let offset = list.contentOffset.y
        list.frame = bounds
        list.layoutIfNeeded()
        if old != height, old > 0 {
            // The keyboard pushes the text up instead of covering it.
            list.contentOffset.y = follows ? layout.positions.end(in: height) : layout.positions.clamp(offset + old - height, in: height)
        }
        updating = false
        measure()
        jump.frame = CGRect(x: bounds.width - sides.right - 58, y: bounds.height - 58, width: 44, height: 44)
        report()
    }

    private func currentAnchor() -> ScrollAnchor {
        ScrollAnchor(keys: rows.map(\.key), positions: layout.positions, offset: list.contentOffset.y, height: list.bounds.height) {
            self.rows[$0].kind != .message
        }
    }

    private func restore(_ anchor: ScrollAnchor?) {
        let height = list.bounds.height
        // Setting the property, unlike the animated method, lets a scroll that
        // is under way go on.
        if let anchor, let offset = anchor.offset(keys: places, positions: layout.positions, height: height) {
            if abs(offset - list.contentOffset.y) > 0.5 { list.contentOffset.y = offset }
        } else if follows, !list.isTracking {
            list.contentOffset.y = layout.positions.end(in: height)
        }
    }

    func scrollToEnd(animated: Bool) {
        follows = true
        let end = layout.positions.end(in: list.bounds.height)
        // A long way is not worth watching.
        let near = end - list.contentOffset.y < list.bounds.height * 4
        list.setContentOffset(CGPoint(x: 0, y: end), animated: animated && near && !UIAccessibility.isReduceMotionEnabled)
        report()
    }

    /// Shows a row in the middle. Returns whether that is also the end, or nil
    /// if there is no such row.
    func scroll(to key: String) -> Bool? {
        guard let row = places[key], row < layout.positions.count else { return nil }
        let height = list.bounds.height
        let middle = layout.positions.tops[row] + layout.positions.height(row) / 2
        updating = true
        list.setContentOffset(CGPoint(x: 0, y: layout.positions.clamp(middle - height / 2, in: height)), animated: false)
        updating = false
        follows = atEnd
        showJump()
        reported = (atEnd, atStart)
        UIAccessibility.post(notification: .layoutChanged, argument: list.cellForItem(at: IndexPath(item: row, section: 0)))
        return atEnd
    }

    private var atEnd: Bool { list.contentOffset.y >= layout.positions.end(in: list.bounds.height) - 24 }
    /// Early enough to load more before the end is reached.
    private var atStart: Bool { list.contentOffset.y < list.bounds.height * 1.5 }

    /// With a keyboard and large text there may be no room for the button.
    private func showJump() { jump.isHidden = atEnd || bounds.height < 72 }

    private func report() {
        guard metrics != nil, !rows.isEmpty else { jump.isHidden = true; return }
        showJump()
        let now = (bottom: atEnd, top: atStart)
        // While older messages are missing the start stays interesting: each
        // batch that did not fill the screen asks for the next.
        if let reported, reported == now { return }
        reported = now
        onScroll(now.bottom, now.top)
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard !updating else { return }
        // Going to the end is decided when it starts, not on the way.
        if scrollView.isTracking || scrollView.isDecelerating || UIAccessibility.isVoiceOverRunning { follows = atEnd }
        report()
    }

    /// Asks for older messages again after some arrived.
    func reportAgain() {
        if reported?.top == true { reported = nil }
        report()
    }

    // MARK: Cells

    func collectionView(_ list: UICollectionView, willDisplay cell: UICollectionViewCell, forItemAt path: IndexPath) { (cell as? MessageCell)?.play(true) }
    func collectionView(_ list: UICollectionView, didEndDisplaying cell: UICollectionViewCell, forItemAt path: IndexPath) { (cell as? MessageCell)?.play(false) }

    func collectionView(_ list: UICollectionView, contextMenuConfigurationForItemsAt paths: [IndexPath], point: CGPoint) -> UIContextMenuConfiguration? {
        guard let path = paths.first, let cell = list.cellForItem(at: path) as? MessageCell, let row = cell.row else { return nil }
        let place = list.convert(point, to: cell.contentView)
        let (link, image) = (cell.link(at: place), cell.image(at: place))
        return UIContextMenuConfiguration(identifier: row.key as NSString, previewProvider: nil) { [weak self] _ in self?.menu(row, link, image) }
    }
}
