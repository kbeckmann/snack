import UIKit

/// One image on the whole screen: pinch or double-tap to zoom, drag down or up
/// to close.
final class ImageViewer: UIViewController, UIScrollViewDelegate, UIGestureRecognizerDelegate {
    private let source: Row.Image
    private let missing: () -> Void
    private let scroll = UIScrollView()
    private let picture = FileImageView()
    private let bar = UIStackView()
    private lazy var drag = UIPanGestureRecognizer(target: self, action: #selector(dragged))
    private var fitted = CGSize.zero

    init(_ source: Row.Image, missing: @escaping () -> Void) {
        (self.source, self.missing) = (source, missing)
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .overFullScreen
        modalTransitionStyle = .crossDissolve
        modalPresentationCapturesStatusBarAppearance = true
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not used") }

    override var prefersStatusBarHidden: Bool { true }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        view.accessibilityViewIsModal = true
        scroll.delegate = self
        scroll.showsVerticalScrollIndicator = false
        scroll.showsHorizontalScrollIndicator = false
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.decelerationRate = .fast
        scroll.frame = view.bounds
        scroll.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(scroll)

        picture.contentMode = .scaleAspectFit
        picture.isAccessibilityElement = true
        picture.accessibilityTraits = .image
        picture.accessibilityLabel = "Image"
        scroll.addSubview(picture)

        let double = UITapGestureRecognizer(target: self, action: #selector(doubleTapped))
        double.numberOfTapsRequired = 2
        scroll.addGestureRecognizer(double)
        let single = UITapGestureRecognizer(target: self, action: #selector(tapped))
        single.require(toFail: double)
        scroll.addGestureRecognizer(single)
        drag.delegate = self
        scroll.addGestureRecognizer(drag)

        bar.axis = .horizontal
        bar.distribution = .equalSpacing
        bar.addArrangedSubview(button("xmark", "Close", #selector(close)))
        bar.addArrangedSubview(button("square.and.arrow.up", "Share", #selector(share)))
        bar.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(bar)
        NSLayoutConstraint.activate([
            bar.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 4),
            bar.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor, constant: 8),
            bar.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor, constant: -8),
        ])

        picture.keeps = false
        picture.plays = true
    }

    /// Loads the image at the size it has on the screen, or larger once it is
    /// zoomed. 3000 pixels stay sharp and take up to 36 MB.
    private func load(pixels: CGFloat) {
        let most = min(3000, max(source.width, source.height, 1))
        picture.show(source.path, pixels: Int(min(CGFloat(most), pixels.rounded(.up)))) { [weak self] in
            self?.missing()
            self?.close()
        }
        // The small one from the transcript, until the sharp one is there.
        if picture.image == nil { picture.image = ImageStore.shared.preview(source.path) }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        // Not when something covers the viewer, such as the share sheet.
        if isBeingDismissed { picture.clear() }
    }

    private func button(_ symbol: String, _ label: String, _ action: Selector) -> UIButton {
        var style = UIButton.Configuration.filled()
        style.image = UIImage(systemName: symbol)
        style.baseBackgroundColor = UIColor(white: 0.1, alpha: 0.6)
        style.baseForegroundColor = .white
        style.cornerStyle = .capsule
        let button = UIButton(configuration: style)
        button.accessibilityLabel = label
        button.addTarget(self, action: action, for: .touchUpInside)
        NSLayoutConstraint.activate([button.widthAnchor.constraint(equalToConstant: 44), button.heightAnchor.constraint(equalToConstant: 44)])
        return button
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let space = view.bounds.size
        guard space.width > 0, space.height > 0, space != fitted else { return }
        fitted = space
        let (width, height) = (CGFloat(max(1, source.width)), CGFloat(max(1, source.height)))
        let scale = min(space.width / width, space.height / height)
        scroll.zoomScale = 1
        picture.frame = CGRect(x: 0, y: 0, width: width * scale, height: height * scale)
        scroll.contentSize = picture.frame.size
        load(pixels: max(picture.frame.width, picture.frame.height) * max(1, traitCollection.displayScale))
        scroll.minimumZoomScale = 1
        // To the image's own pixels, and at least three times.
        scroll.maximumZoomScale = max(3, 1 / (scale * max(1, traitCollection.displayScale)) * 2)
        center()
    }

    private func center() {
        let (space, size) = (scroll.bounds.size, scroll.contentSize)
        let (x, y) = (max(0, (space.width - size.width) / 2), max(0, (space.height - size.height) / 2))
        scroll.contentInset = UIEdgeInsets(top: y, left: x, bottom: y, right: x)
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { picture }
    func scrollViewDidZoom(_ scrollView: UIScrollView) {
        center()
        if scrollView.zoomScale > 1.2 { load(pixels: .infinity) }
    }

    @objc private func tapped() {
        // VoiceOver needs the buttons.
        let shows = bar.alpha < 0.5 || UIAccessibility.isVoiceOverRunning
        UIView.animate(withDuration: 0.2) { self.bar.alpha = shows ? 1 : 0 }
    }

    @objc private func doubleTapped(_ tap: UITapGestureRecognizer) {
        if scroll.zoomScale > 1.01 { return scroll.setZoomScale(1, animated: true) }
        let scale = min(scroll.maximumZoomScale, 3)
        let point = tap.location(in: picture)
        let size = CGSize(width: scroll.bounds.width / scale, height: scroll.bounds.height / scale)
        scroll.zoom(to: CGRect(x: point.x - size.width / 2, y: point.y - size.height / 2, width: size.width, height: size.height), animated: true)
    }

    // Only while the whole image is in view, and only up or down; otherwise a
    // drag moves the image.
    func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
        guard recognizer === drag else { return true }
        let velocity = drag.velocity(in: view)
        return scroll.zoomScale <= 1.01 && abs(velocity.y) > abs(velocity.x)
    }

    @objc private func dragged() {
        let distance = drag.translation(in: view).y
        switch drag.state {
        case .changed:
            scroll.transform = CGAffineTransform(translationX: 0, y: distance)
            view.backgroundColor = UIColor(white: 0, alpha: max(0.2, 1 - abs(distance) / 400))
        case .ended where abs(distance) > 110 || abs(drag.velocity(in: view).y) > 900:
            UIView.animate(withDuration: 0.2) {
                self.scroll.transform = CGAffineTransform(translationX: 0, y: distance < 0 ? -self.view.bounds.height : self.view.bounds.height)
                self.view.backgroundColor = .clear
                self.bar.alpha = 0
            } completion: { _ in self.dismiss(animated: false) }
        case .ended, .cancelled, .failed:
            UIView.animate(withDuration: 0.25, delay: 0, usingSpringWithDamping: 0.85, initialSpringVelocity: 0) {
                self.scroll.transform = .identity
                self.view.backgroundColor = .black
            }
        default: break
        }
    }

    @objc private func close() { dismiss(animated: true) }

    override func accessibilityPerformEscape() -> Bool { close(); return true }

    @objc private func share(_ sender: UIButton) {
        let sheet = UIActivityViewController(activityItems: [URL(filePath: source.path)], applicationActivities: nil)
        // An iPad shows it beside the button, and needs to know which.
        sheet.popoverPresentationController?.sourceView = sender
        present(sheet, animated: true)
    }
}
