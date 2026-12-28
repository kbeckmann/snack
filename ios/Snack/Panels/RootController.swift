import SwiftUI
import UIKit

/// Shows the login or the chats, whichever fits the session.
final class RootController: UIViewController {
    private let model: AppModel
    private var shown: UIViewController?

    init(model: AppModel) {
        self.model = model
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not used") }

    override var childForStatusBarStyle: UIViewController? { shown }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = Palette.window
        model.sessionChanged = { [weak self] in self?.update() }
        update()
    }

    private func update() {
        let connected = model.session.phase == .connected
        if connected ? shown is PanelController : shown is UIHostingController<LoginView> { return }
        let old = shown
        old?.presentedViewController?.dismiss(animated: false)
        let new: UIViewController = connected ? PanelController(model: model) : UIHostingController(rootView: LoginView(model: model))
        old?.willMove(toParent: nil)
        addChild(new)
        new.view.backgroundColor = Palette.window
        new.view.frame = view.bounds
        new.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(new.view)
        old?.view.removeFromSuperview()
        old?.removeFromParent()
        new.didMove(toParent: self)
        shown = new
    }
}
