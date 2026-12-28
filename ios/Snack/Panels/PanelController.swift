import SwiftUI
import UIKit

/// Holds the three panels and moves them; `PanelLayout` says where they go.
final class PanelController: UIViewController, UIGestureRecognizerDelegate {
    private let model: AppModel
    private let left: UIViewController
    private let center: ChatController
    private let right: UIViewController
    private let shade = UIControl()
    private lazy var pan = UIPanGestureRecognizer(target: self, action: #selector(dragged))
    private var layout = PanelLayout()
    private var place = PanelLayout.Place.center
    private var offset: CGFloat = 0
    /// Where a drag began, for one that catches a moving panel.
    private var start: CGFloat = 0
    private var covered = false

    init(model: AppModel) {
        self.model = model
        left = UIHostingController(rootView: SidebarView(model: model))
        center = ChatController(model: model)
        right = UIHostingController(rootView: MembersView(model: model))
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = Palette.footer
        for child in [left, right, center] {
            addChild(child)
            view.addSubview(child.view)
            child.didMove(toParent: self)
        }
        left.view.backgroundColor = Palette.sidebar
        right.view.backgroundColor = Palette.sidebar
        shade.backgroundColor = UIColor(white: 0, alpha: 0.45)
        shade.alpha = 0
        shade.isAccessibilityElement = true
        shade.accessibilityLabel = "Back to the chat"
        shade.accessibilityTraits = .button
        shade.addAction(UIAction { [weak self] _ in self?.show(.center) }, for: .touchUpInside)
        view.addSubview(shade)
        pan.delegate = self
        view.addGestureRecognizer(pan)

        model.showChat = { [weak self] in self?.show(.center) }
        model.togglePanel = { [weak self] place in
            guard let self else { return }
            self.show(self.place == place ? .center : place)
        }
        followConversation()
    }

    /// Only rooms have a right panel.
    private func followConversation() {
        let isRoom = withObservationTracking { model.conversation.kind == .room } onChange: { [weak self] in
            // Called before the change, so look again afterwards.
            DispatchQueue.main.async { [weak self] in self?.followConversation() }
        }
        guard isRoom != layout.hasRight else { return }
        layout.hasRight = isRoom
        updateSides()
        if viewIfLoaded?.window != nil { show(place, haptic: false) }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        updateSides()
        guard view.bounds.size != layout.size, view.bounds.width > 0 else { return }
        // With nothing open yet, a narrow screen starts with the list.
        if layout.size == .zero, model.conversation.kind == .none { place = .left }
        layout.size = view.bounds.size
        updateSides()
        place = layout.valid(place)
        move(to: layout.offset(at: place))
        settled()
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        updateSides()
    }

    private func updateSides() {
        let insets = view.safeAreaInsets
        if insets.left != layout.leftInset || insets.right != layout.rightInset {
            (layout.leftInset, layout.rightInset) = (insets.left, insets.right)
            if layout.size != .zero { move(to: layout.offset(at: place)) }
        }
        // Only real changes, each of which draws the header again.
        if model.showsList != layout.leftPinned { model.showsList = layout.leftPinned }
        if model.showsPeople != layout.rightPinned { model.showsPeople = layout.rightPinned }
        center.sides = UIEdgeInsets(top: 0, left: layout.leftPinned ? 0 : insets.left, bottom: 0, right: layout.rightPinned ? 0 : insets.right)
    }

    private func move(to offset: CGFloat) {
        self.offset = offset
        let frames = layout.frames(offset: offset)
        left.view.frame = frames.left
        right.view.frame = frames.right
        center.view.frame = frames.center
        shade.frame = frames.center
        let full = abs(layout.offset(at: offset > 0 ? .left : .right))
        shade.alpha = full > 0 ? min(1, abs(offset) / full) : 0
        // Only what can be seen has to be drawn.
        left.view.isHidden = !layout.leftPinned && offset <= 0
        right.view.isHidden = !layout.rightPinned && offset >= 0
        // Beside a pinned list the chat slides below it.
        if layout.leftPinned { view.bringSubviewToFront(left.view) } else { view.sendSubviewToBack(left.view) }
    }

    func show(_ wanted: PanelLayout.Place, velocity: CGFloat = 0, haptic: Bool = true) {
        let new = layout.valid(wanted)
        if new != .center { view.endEditing(true) }
        let changed = new != place
        place = new
        let target = layout.offset(at: new)
        let distance = target - offset
        if changed, haptic { UISelectionFeedbackGenerator().selectionChanged() }
        // The panel must be there before it slides into view.
        if target > 0 || offset > 0 { left.view.isHidden = false }
        if target < 0 || offset < 0 { right.view.isHidden = false }
        let showing = (left: left.view.isHidden, right: right.view.isHidden)
        UIView.animate(withDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.35, delay: 0, usingSpringWithDamping: 0.9,
            initialSpringVelocity: abs(distance) > 1 ? min(30, abs(velocity / distance)) : 0, options: [.allowUserInteraction, .beginFromCurrentState]) {
            self.move(to: target)
            // Hidden only at the end, or it would vanish at once.
            (self.left.view.isHidden, self.right.view.isHidden) = showing
        } completion: { [weak self] done in
            guard let self, done, self.offset == target else { return }
            self.move(to: target)
        }
        settled()
    }

    /// Tells VoiceOver and the engine what can be seen.
    private func settled() {
        let open = layout.offset(at: place) != 0
        shade.isAccessibilityElement = open
        center.view.accessibilityElementsHidden = open
        left.view.accessibilityElementsHidden = !layout.leftPinned && place != .left
        right.view.accessibilityElementsHidden = !layout.rightPinned && place != .right
        guard open != covered else { return }
        covered = open
        // New messages do not count as read behind a panel.
        model.send("covered", ["covered": .bool(open)])
        UIAccessibility.post(notification: .screenChanged, argument: nil)
    }

    override func accessibilityPerformEscape() -> Bool {
        guard layout.offset(at: place) != 0 else { return false }
        show(.center)
        return true
    }

    // MARK: Dragging

    func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
        guard recognizer === pan else { return true }
        let velocity = pan.velocity(in: view)
        guard abs(velocity.x) > abs(velocity.y) * 1.4 else { return false }
        return layout.canDrag(from: place, by: velocity.x > 0 ? 1 : -1)
    }

    /// Scrolling waits until this drag has decided that it goes up or down,
    /// which it does with the first movement.
    func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        recognizer === pan && other is UIPanGestureRecognizer && other.view is UIScrollView
    }

    @objc private func dragged() {
        switch pan.state {
        case .began:
            // Take over from an animation where it is now.
            if let shown = center.view.layer.presentation() {
                offset = shown.frame.minX - (layout.leftPinned ? layout.leftWidth : 0)
                for view in [left.view, center.view, right.view, shade] as [UIView] { view.layer.removeAllAnimations() }
            }
            start = offset - layout.offset(at: place)
            view.endEditing(true)
        case .changed: move(to: layout.drag(from: place, by: start + pan.translation(in: view).x))
        case .ended, .cancelled, .failed:
            let velocity = pan.state == .ended ? pan.velocity(in: view).x : 0
            show(layout.rest(from: place, at: offset, velocity: velocity), velocity: velocity)
        default: break
        }
    }
}
