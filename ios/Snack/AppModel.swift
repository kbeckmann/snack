import Observation
import UIKit
import UserNotifications

/// What the chat screen, which is not SwiftUI, needs to hear about.
@MainActor protocol ChatScreen: AnyObject {
    func conversationChanged()
    func transcriptChanged()
    func composerChanged(_ update: ComposerUpdate)
    func scroll(to target: ScrollTarget)
}

/// The engine's state as the app shows it, and the way to act on it.
@MainActor @Observable final class AppModel {
    private(set) var session = Session()
    private(set) var sidebar = Sidebar()
    private(set) var conversation = Conversation()
    private(set) var members = Members()
    private(set) var find = Find()
    /// Panels that are always open beside the chat, and need no button.
    var showsList = false
    var showsPeople = false
    /// Space for the camera beside the chat. Colors and lines go below it.
    var chatSides = UIEdgeInsets.zero
    /// Why the engine is not running, if it should be.
    private(set) var stopped: String?

    @ObservationIgnored private(set) var transcript = Transcript()
    @ObservationIgnored private(set) var composer: ComposerUpdate?
    @ObservationIgnored weak var chat: ChatScreen?
    /// Shows the chat after a conversation was picked.
    @ObservationIgnored var showChat: () -> Void = {}
    @ObservationIgnored var togglePanel: (PanelLayout.Place) -> Void = { _ in }
    @ObservationIgnored var sessionChanged: () -> Void = {}

    @ObservationIgnored private var engine: Engine?
    /// Counts engines, so that events of an earlier one are dropped.
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var askedToNotify = false
    /// A conversation to open as soon as it is there: its alert started the
    /// app, and rooms have to be joined first.
    @ObservationIgnored private var wanted: (jid: String, until: Date)?

    func start() {
        guard engine == nil else { return }
        generation += 1
        let generation = generation
        do {
            let files = FileManager.default
            let data = try files.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true).appending(path: "Snack")
            let cache = try files.url(for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true).appending(path: "Snack")
            engine = try Engine(data: data, cache: cache) { [weak self] event in
                DispatchQueue.main.async { [weak self] in self?.receive(event, generation) }
            }
            stopped = nil
        } catch {
            stopped = error.localizedDescription
        }
        sessionChanged()
    }

    func send(_ action: String, _ fields: [String: JSON] = [:]) { engine?.send(action, fields) }

    func press(_ button: EngineButton) { engine?.send(button.action) }

    func open(_ row: Sidebar.Row) {
        switch row.kind {
        case .room, .chat: send("select", ["jid": .text(row.jid)])
        case .earlier: send("reopen", ["jid": .text(row.jid)])
        case .pending:
            if row.failed == true { send("retry_join", ["jid": .text(row.jid)]) }
            return
        }
        showChat()
    }

    func open(notification jid: String) {
        wanted = (jid, Date(timeIntervalSinceNow: 30))
        openWanted()
    }

    private func openWanted() {
        guard let wanted, session.phase == .connected else { return }
        guard wanted.until > Date() else { self.wanted = nil; return }
        guard let row = sidebar.groups.lazy.flatMap(\.rows).first(where: { $0.jid == wanted.jid }), row.kind != .pending else { return }
        self.wanted = nil
        open(row)
    }

    func message(_ member: Members.Member) {
        guard let jid = member.jid else { return }
        send("member_chat", ["view": .int(members.view), "name": .text(member.name), "jid": .text(jid)])
        showChat()
    }

    private func receive(_ event: Engine.Event, _ generation: Int) {
        guard generation == self.generation else { return }
        switch event {
        case .session(let new):
            let old = session.phase
            session = new
            if old != new.phase { phaseChanged() }
        case .sidebar(let new):
            sidebar = new
            openWanted()
        case .conversation(let new):
            conversation = new
            chat?.conversationChanged()
        case .members(let new): members = new
        case .find(let new): find = new
        case .transcript(let update):
            if transcript.apply(update) { chat?.transcriptChanged() } else { send("resync") }
        case .composer(let update):
            composer = update
            chat?.composerChanged(update)
        case .scroll(let target): chat?.scroll(to: target)
        case .copy(let text): UIPasteboard.general.string = text
        case .openURL(let link): Links.open(link)
        case .notify(let alert): notify(alert)
        case .unreadable: Engine.log.error("The app may show old information")
        case .stopped(let error): engineStopped(error)
        }
    }

    private func phaseChanged() {
        sessionChanged()
        guard session.phase == .connected else { return }
        openWanted()
        guard !askedToNotify else { return }
        askedToNotify = true
        Task { _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) }
    }

    /// The engine only ends by itself after an internal error.
    private func engineStopped(_ error: String?) {
        guard let old = engine else { return }
        engine = nil
        generation += 1
        DispatchQueue.global().async { old.shutDown() }
        stopped = error ?? "Snack has stopped."
        session = Session()
        sessionChanged()
    }

    /// Saves and disconnects while the app is being closed.
    func terminate() {
        guard let engine else { return }
        self.engine = nil
        generation += 1
        // The system waits about five seconds for the app to end.
        let done = DispatchSemaphore(value: 0)
        DispatchQueue.global(qos: .userInitiated).async { engine.shutDown(); done.signal() }
        _ = done.wait(timeout: .now() + 4)
    }

    private func notify(_ alert: Alert) {
        let content = UNMutableNotificationContent()
        content.title = alert.title
        content.body = alert.body
        content.sound = .default
        content.threadIdentifier = alert.conversation
        content.userInfo = ["conversation": alert.conversation]
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
    }
}

enum Links {
    @MainActor static func open(_ text: String) {
        guard let url = url(text) else { return }
        UIApplication.shared.open(url)
    }

    /// Messages come from others: a link may open a page, not another app's
    /// private actions.
    static func url(_ text: String) -> URL? {
        guard let url = URL(string: text), let scheme = url.scheme?.lowercased(), ["http", "https"].contains(scheme) else { return nil }
        return url
    }
}
