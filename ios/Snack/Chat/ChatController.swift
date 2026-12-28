import SwiftUI
import UIKit

/// The middle panel: header, messages and the text field.
final class ChatController: UIViewController, ChatScreen, MessageActions {
    private let model: AppModel
    private let transcript = TranscriptView()
    private let composer = ComposerView()
    private let empty: UIHostingController<EmptyChatView>
    private let header: UIHostingController<ChatHeader>
    private var shownView = -1
    private var sideEdges: [NSLayoutConstraint] = []

    init(model: AppModel) {
        self.model = model
        header = UIHostingController(rootView: ChatHeader(model: model))
        empty = UIHostingController(rootView: EmptyChatView(model: model))
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = Palette.window
        view.clipsToBounds = true
        header.sizingOptions = .intrinsicContentSize
        for host in [header, empty] as [UIViewController] {
            addChild(host)
            host.view.backgroundColor = .clear
            view.addSubview(host.view)
            host.didMove(toParent: self)
        }
        // The controller places them inside the safe area itself.
        header.safeAreaRegions = []
        empty.safeAreaRegions = []
        view.addSubview(transcript)
        view.addSubview(composer)
        for part in [header.view!, empty.view!, transcript, composer] { part.translatesAutoresizingMaskIntoConstraints = false }
        header.view.setContentHuggingPriority(.required, for: .vertical)
        header.view.setContentCompressionResistancePriority(.required, for: .vertical)
        let (area, keyboard) = (view.safeAreaLayoutGuide, view.keyboardLayoutGuide)
        sideEdges = [empty.view.leadingAnchor.constraint(equalTo: view.leadingAnchor), view.trailingAnchor.constraint(equalTo: empty.view.trailingAnchor)]
        NSLayoutConstraint.activate(sideEdges + [
            header.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            transcript.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            transcript.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            header.view.topAnchor.constraint(equalTo: area.topAnchor),
            transcript.topAnchor.constraint(equalTo: header.view.bottomAnchor),
            transcript.bottomAnchor.constraint(equalTo: composer.topAnchor),
            composer.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            composer.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            composer.bottomAnchor.constraint(equalTo: keyboard.topAnchor),
            empty.view.topAnchor.constraint(equalTo: header.view.bottomAnchor),
            empty.view.bottomAnchor.constraint(equalTo: area.bottomAnchor),
        ])

        transcript.actions = self
        transcript.menu = { [weak self] row, link, image in self?.menu(row, link, image) }
        transcript.onScroll = { [weak self] bottom, top in
            guard let self else { return }
            self.model.send("scrolled", ["view": .int(self.model.transcript.view), "bottom": .bool(bottom), "top": .bool(top)])
        }
        composer.send = { [weak self] action, fields in self?.model.send(action, fields) }
        NotificationCenter.default.addObserver(self, selector: #selector(timesChanged), name: UIApplication.significantTimeChangeNotification, object: nil)

        model.chat = self
        conversationChanged()
        transcriptChanged()
        if let draft = model.composer { composerChanged(draft) }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        composer.maximumHeight = max(80, view.bounds.height * 0.3)
        // A drag that closes the keyboard starts at the text field above it.
        let padding = composer.bounds.height
        if view.keyboardLayoutGuide.keyboardDismissPadding != padding { view.keyboardLayoutGuide.keyboardDismissPadding = padding }
    }

    /// Space for the camera beside the screen. Given from outside, because the
    /// view's own safe area changes while a panel slides, and with it would
    /// the width of every message.
    var sides = UIEdgeInsets.zero {
        didSet {
            guard sides != oldValue else { return }
            loadViewIfNeeded()
            (sideEdges[0].constant, sideEdges[1].constant) = (sides.left, sides.right)
            model.chatSides = sides
            transcript.sides = sides
            composer.sides = sides
        }
    }

    @objc private func timesChanged() { transcript.timesChanged() }

    // MARK: From the engine

    func conversationChanged() {
        let conversation = model.conversation
        let open = conversation.kind != .none
        transcript.isHidden = !open
        composer.isHidden = !open
        empty.view.isHidden = open
        if !open { view.endEditing(true) }
        composer.show(conversation)
    }

    func transcriptChanged() {
        if model.transcript.view != shownView {
            shownView = model.transcript.view
            transcript.reset()
        }
        transcript.show(model.transcript.rows)
        transcript.reportAgain()
    }

    func composerChanged(_ update: ComposerUpdate) { composer.apply(update) }

    func scroll(to target: ScrollTarget) {
        guard target.view == model.transcript.view else { return }
        guard let row = target.row, let token = target.token else { return transcript.scrollToEnd(animated: true) }
        view.layoutIfNeeded()
        // Answered in any case: the engine ignores scrolling until then.
        model.send("found", ["token": .text(token), "bottom": .bool(transcript.scroll(to: row) ?? false)])
    }

    // MARK: From messages

    func openLink(_ link: String) { Links.open(link) }

    func openImage(_ image: Row.Image) {
        view.endEditing(true)
        present(ImageViewer(image) { [weak self] in self?.imageMissing(image) }, animated: true)
    }

    /// The system may empty the cache folder while the app is not running;
    /// the engine then loads the image again. A damaged file stays as it is.
    func imageMissing(_ image: Row.Image) {
        guard !FileManager.default.fileExists(atPath: image.path) else { return }
        model.send("image_missing", ["url": .text(image.url)])
    }

    func openText(of row: Row) {
        view.endEditing(true)
        let page = UIHostingController(rootView: WholeMessageView(title: row.from, text: row.text))
        page.sheetPresentationController?.detents = [.medium(), .large()]
        page.sheetPresentationController?.prefersGrabberVisible = true
        present(page, animated: true)
    }

    func quote(_ row: Row) { composer.quote(row.message) }
    func copy(_ row: Row) { UIPasteboard.general.string = row.text }

    private func menu(_ row: Row, _ link: String?, _ image: Row.Image?) -> UIMenu {
        var items: [UIMenuElement] = []
        if let link = link ?? image?.url {
            items.append(UIMenu(options: .displayInline, children: [
                UIAction(title: "Open Link", image: UIImage(systemName: "safari")) { [weak self] _ in self?.openLink(link) },
                UIAction(title: "Copy Link", image: UIImage(systemName: "link")) { _ in UIPasteboard.general.string = link },
            ]))
        }
        items.append(UIAction(title: "Copy", image: UIImage(systemName: "doc.on.doc")) { [weak self] _ in self?.copy(row) })
        // Messages that are not stored yet have no number to quote them by.
        if row.message > 0 { items.append(UIAction(title: "Quote", image: UIImage(systemName: "text.quote")) { [weak self] _ in self?.quote(row) }) }
        items.append(UIAction(title: "Select Text", image: UIImage(systemName: "selection.pin.in.out")) { [weak self] _ in self?.openText(of: row) })
        return UIMenu(children: items)
    }
}
