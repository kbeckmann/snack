import Network
import UIKit
import UserNotifications

@main final class AppDelegate: UIResponder, UIApplicationDelegate {
    let model = AppModel()
    private lazy var life = Lifecycle(model: model)

    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        model.start()
        life.start()
        return true
    }

    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = SceneDelegate.self
        return configuration
    }

    func applicationDidReceiveMemoryWarning(_ application: UIApplication) {
        ImageStore.shared.clear()
        model.send("low_memory")
    }

    func applicationWillTerminate(_ application: UIApplication) { model.terminate() }

    func enteredBackground() { life.enteredBackground() }
    func enteredForeground() { life.enteredForeground() }
}

extension AppDelegate: UNUserNotificationCenterDelegate {
    // The system calls these on any thread.
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        // The engine only alerts about what is not on screen.
        done([.banner, .sound])
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler done: @escaping () -> Void) {
        let conversation = response.notification.request.content.userInfo["conversation"] as? String
        DispatchQueue.main.async {
            if let conversation, let app = UIApplication.shared.delegate as? AppDelegate { app.model.open(notification: conversation) }
        }
        done()
    }
}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private var app: AppDelegate? { UIApplication.shared.delegate as? AppDelegate }

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene, let app else { return }
        let window = UIWindow(windowScene: scene)
        window.tintColor = Palette.accent
        window.backgroundColor = Palette.window
        window.rootViewController = RootController(model: app.model)
        window.makeKeyAndVisible()
        self.window = window
    }

    func sceneWillEnterForeground(_ scene: UIScene) { app?.enteredForeground() }
    func sceneDidEnterBackground(_ scene: UIScene) { app?.enteredBackground() }
}

/// Tells the engine what the system does to the app: iOS suspends it soon
/// after it leaves the screen, and networks come and go.
@MainActor final class Lifecycle {
    private let model: AppModel
    private let network = NWPathMonitor()
    private var knowsNetwork = false
    private var left: Date?
    private var task = UIBackgroundTaskIdentifier.invalid
    private var pause: DispatchWorkItem?

    init(model: AppModel) { self.model = model }

    func start() {
        network.pathUpdateHandler = { [weak self] path in
            let usable = path.status == .satisfied
            DispatchQueue.main.async { [weak self] in self?.networkChanged(usable) }
        }
        network.start(queue: DispatchQueue(label: "snack.network"))
        NotificationCenter.default.addObserver(self, selector: #selector(timeZoneChanged), name: .NSSystemTimeZoneDidChange, object: nil)
    }

    private func networkChanged(_ usable: Bool) {
        // The first report is how things are, not a change.
        if knowsNetwork, usable { model.send("network") }
        knowsNetwork = true
    }

    @objc private func timeZoneChanged() {
        NSTimeZone.resetSystemTimeZone()
        Times.reset()
        model.send("time_zone")
    }

    func enteredBackground() {
        left = Date()
        // What is on screen keeps its images; the rest is read again if needed.
        ImageStore.shared.clear()
        model.send("background")
        endTask()
        // The system allows about 30 seconds. Until then messages still arrive
        // and can alert; then the connection is closed properly, instead of
        // leaving the server with a dead one.
        task = UIApplication.shared.beginBackgroundTask(withName: "Stay connected") { [weak self] in
            MainActor.assumeIsolated { self?.pauseNow() }
        }
        let pause = DispatchWorkItem { [weak self] in self?.pauseNow() }
        self.pause = pause
        DispatchQueue.main.asyncAfter(deadline: .now() + 20, execute: pause)
    }

    private func pauseNow() {
        guard task != .invalid else { return }
        pause?.cancel()
        model.send("pause")
        // Time for the engine to say goodbye to the server.
        let ending = task
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { UIApplication.shared.endBackgroundTask(ending) }
        task = .invalid
    }

    func enteredForeground() {
        pause?.cancel()
        endTask()
        guard let left else { return }
        self.left = nil
        model.send("foreground", ["away_ms": .int(Int(max(0, Date().timeIntervalSince(left)) * 1000))])
    }

    private func endTask() {
        guard task != .invalid else { return }
        UIApplication.shared.endBackgroundTask(task)
        task = .invalid
    }
}
