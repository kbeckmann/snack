import UIKit

/// The text field, which has a few keys of its own on a hardware keyboard.
final class ComposerTextView: UITextView {
    var onSend: () -> Void = {}
    var onComplete: (_ backward: Bool) -> Void = { _ in }

    override var keyCommands: [UIKeyCommand]? {
        // While a character is being composed, Return and Tab belong to that.
        guard markedTextRange == nil else { return super.keyCommands }
        let commands = [
            UIKeyCommand(input: "\r", modifierFlags: [], action: #selector(sendKey)),
            UIKeyCommand(input: "\t", modifierFlags: [], action: #selector(completeKey)),
            UIKeyCommand(input: "\t", modifierFlags: .shift, action: #selector(completeBackwardKey)),
        ]
        for command in commands { command.wantsPriorityOverSystemBehavior = true }
        return commands + (super.keyCommands ?? [])
    }

    @objc private func sendKey() { onSend() }
    @objc private func completeKey() { onComplete(false) }
    @objc private func completeBackwardKey() { onComplete(true) }
}

/// Writes messages. The engine owns the drafts; this view sends it every
/// change with a number, and takes back only answers to the latest one, so
/// that fast typing is never overwritten.
final class ComposerView: UIView, UITextViewDelegate {
    var send: (_ action: String, _ fields: [String: JSON]) -> Void = { _, _ in }

    private let text = ComposerTextView()
    private let placeholder = UILabel()
    private let button = UIButton(configuration: .filled())
    private let complete = UIButton(configuration: .plain())
    private let box = UIView()
    private var textHeight: NSLayoutConstraint!
    private var leading: NSLayoutConstraint!
    private var trailing: NSLayoutConstraint!
    private var view = 0
    private var seq = 0
    /// Set from sending until the engine has said what is left of the draft.
    private var waiting: DispatchWorkItem?
    private var applying = false

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = Palette.window
        box.backgroundColor = Palette.surface
        box.layer.cornerRadius = 20
        box.layer.cornerCurve = .continuous

        text.delegate = self
        text.backgroundColor = .clear
        text.textColor = Palette.text
        text.font = .preferredFont(forTextStyle: .body)
        text.adjustsFontForContentSizeCategory = true
        text.textContainerInset = UIEdgeInsets(top: 10, left: 0, bottom: 10, right: 0)
        text.textContainer.lineFragmentPadding = 0
        text.isScrollEnabled = false
        text.accessibilityLabel = "Message"
        text.onSend = { [weak self] in self?.submit() }
        text.onComplete = { [weak self] in self?.completeName(backward: $0) }

        placeholder.font = .preferredFont(forTextStyle: .body)
        placeholder.adjustsFontForContentSizeCategory = true
        placeholder.textColor = Palette.muted
        placeholder.isAccessibilityElement = false

        button.configuration?.image = UIImage(systemName: "arrow.up")
        // The buttons keep their size, so their symbols do too.
        let symbol = UIImage.SymbolConfiguration(pointSize: 17, weight: .medium)
        button.configuration?.preferredSymbolConfigurationForImage = symbol
        button.configuration?.cornerStyle = .capsule
        button.configuration?.baseBackgroundColor = Palette.strong
        button.configuration?.baseForegroundColor = .white
        button.accessibilityLabel = "Send"
        button.addAction(UIAction { [weak self] _ in self?.submit() }, for: .primaryActionTriggered)
        complete.configuration?.image = UIImage(systemName: "at")
        complete.configuration?.preferredSymbolConfigurationForImage = symbol
        complete.configuration?.contentInsets = .zero
        complete.configuration?.baseForegroundColor = Palette.muted
        complete.accessibilityLabel = "Complete a name"
        complete.accessibilityHint = "Completes the name before the cursor. Again for the next one."
        complete.addAction(UIAction { [weak self] _ in self?.completeName(backward: false) }, for: .primaryActionTriggered)

        for view in [box, button] { view.translatesAutoresizingMaskIntoConstraints = false; addSubview(view) }
        for view in [text, placeholder, complete] { view.translatesAutoresizingMaskIntoConstraints = false; box.addSubview(view) }
        textHeight = text.heightAnchor.constraint(equalToConstant: 40)
        leading = box.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12)
        trailing = button.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -10)
        NSLayoutConstraint.activate([
            box.topAnchor.constraint(equalTo: topAnchor, constant: 6),
            box.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -6),
            leading, trailing,
            button.leadingAnchor.constraint(equalTo: box.trailingAnchor, constant: 8),
            button.bottomAnchor.constraint(equalTo: box.bottomAnchor),
            button.widthAnchor.constraint(equalToConstant: 40),
            button.heightAnchor.constraint(equalToConstant: 40),
            text.topAnchor.constraint(equalTo: box.topAnchor),
            text.bottomAnchor.constraint(equalTo: box.bottomAnchor),
            text.leadingAnchor.constraint(equalTo: box.leadingAnchor, constant: 16),
            text.trailingAnchor.constraint(equalTo: complete.leadingAnchor),
            complete.trailingAnchor.constraint(equalTo: box.trailingAnchor, constant: -2),
            complete.bottomAnchor.constraint(equalTo: box.bottomAnchor),
            complete.widthAnchor.constraint(equalToConstant: 40),
            complete.heightAnchor.constraint(equalToConstant: 40),
            placeholder.leadingAnchor.constraint(equalTo: text.leadingAnchor),
            placeholder.trailingAnchor.constraint(equalTo: text.trailingAnchor),
            placeholder.topAnchor.constraint(equalTo: text.topAnchor, constant: 10),
            textHeight,
        ])
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (view: ComposerView, _) in view.resize() }
        refresh()
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not used") }

    /// Space for the camera beside the screen.
    var sides = UIEdgeInsets.zero {
        didSet { (leading.constant, trailing.constant) = (12 + sides.left, -10 - sides.right) }
    }

    /// How tall the text may get before it scrolls.
    var maximumHeight: CGFloat = 160 { didSet { if maximumHeight != oldValue { resize() } } }

    func show(_ conversation: Conversation) {
        placeholder.text = conversation.placeholder
        text.accessibilityLabel = conversation.placeholder ?? "Message"
        complete.isHidden = conversation.kind != .room
    }

    func apply(_ update: ComposerUpdate) {
        // For another conversation it is the draft that belongs there; for
        // this one it may be older than what was typed since.
        guard update.view != view || update.seq == seq else { return }
        view = update.view
        // Numbers go on from the engine's, so that no old one is used twice.
        seq = max(seq, update.seq)
        finishWaiting()
        applying = true
        if text.text != update.text { text.text = update.text }
        text.selectedRange = NSRange(location: min(max(0, update.cursor), text.text.utf16.count), length: 0)
        applying = false
        refresh()
        if text.isScrollEnabled { text.scrollRangeToVisible(text.selectedRange) }
    }

    private func draft() -> [String: JSON] {
        seq += 1
        let selection = text.selectedRange
        return ["view": .int(view), "seq": .int(seq), "text": .text(text.text), "cursor": .int(selection.location + selection.length)]
    }

    private func submit() {
        guard waiting == nil, !text.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        text.unmarkText()
        send("send", draft())
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        // Until the draft is cleared, new letters would be added to the text
        // that was just sent. That takes a few milliseconds.
        let limit = DispatchWorkItem { [weak self] in self?.waiting = nil }
        waiting = limit
        DispatchQueue.main.asyncAfter(deadline: .now() + 1, execute: limit)
    }

    private func finishWaiting() {
        waiting?.cancel()
        waiting = nil
    }

    private func completeName(backward: Bool) {
        guard waiting == nil, !complete.isHidden else { return }
        text.unmarkText()
        var fields = draft()
        fields["backward"] = .bool(backward)
        send("complete", fields)
        text.becomeFirstResponder()
    }

    func quote(_ id: Int) {
        var fields = draft()
        fields["id"] = .int(id)
        send("quote", fields)
        text.becomeFirstResponder()
    }

    func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool { waiting == nil }

    func textViewDidChange(_ textView: UITextView) {
        guard !applying else { return }
        send("compose", draft())
        refresh()
    }

    private func refresh() {
        placeholder.isHidden = !text.text.isEmpty
        button.isEnabled = !text.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        resize()
    }

    private func resize() {
        guard text.bounds.width > 0 else { return }
        // An empty field may still measure with the font of another text size.
        let line = UIFont.preferredFont(forTextStyle: .body, compatibleWith: traitCollection).lineHeight + 20
        let wanted = ceil(max(line, text.sizeThatFits(CGSize(width: text.bounds.width, height: .greatestFiniteMagnitude)).height))
        let height = min(max(40, wanted), max(40, line, maximumHeight))
        text.isScrollEnabled = wanted > height
        if textHeight.constant != height { textHeight.constant = height }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        // The text is inside the box and has no width before this.
        box.layoutIfNeeded()
        resize()
    }
}
