import Foundation
import os

/// The Rust engine behind its C interface (include/snack.h).
///
/// Events are decoded on the engine's thread, so that long transcripts do not
/// hold up the app, and then handed over in order on the main thread.
final class Engine: @unchecked Sendable {
    enum Event: Sendable {
        case session(Session)
        case sidebar(Sidebar)
        case conversation(Conversation)
        case transcript(TranscriptUpdate)
        case members(Members)
        case composer(ComposerUpdate)
        case find(Find)
        case notify(Alert)
        case openURL(String)
        case copy(String)
        case scroll(ScrollTarget)
        case stopped(String?)
        /// An event could not be read. It must not happen, but if it does the
        /// app is out of date until everything is sent again.
        case unreadable
    }

    struct Failure: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    /// Answers the engine's requests. Called on a queue of its own.
    struct Services: Sendable {
        var secret: @Sendable (Secrets.Request) -> Secrets.Answer = Secrets.answer
        var lookup: @Sendable (String, @escaping @Sendable ([Resolver.Record]?) -> Void) -> Void = Resolver.lookup
    }

    /// Lives as long as the engine may call back.
    private final class Receiver: @unchecked Sendable {
        let deliver: @Sendable (Event) -> Void
        let services: Services
        /// Requests can come before `snack_start` has returned the engine that
        /// must be named in the answer. Until then this queue is held.
        let requests = DispatchQueue(label: "snack.requests", attributes: .concurrent)
        var engine: OpaquePointer?
        /// Left when the engine's thread ends.
        let running = DispatchGroup()

        init(services: Services, deliver: @escaping @Sendable (Event) -> Void) {
            (self.services, self.deliver) = (services, deliver)
            requests.suspend()
            running.enter()
        }

        func start(_ engine: OpaquePointer?) {
            self.engine = engine
            requests.resume()
        }

        func reply(_ request: Int, _ status: Int, _ data: Data = Data()) {
            guard let engine else { return }
            data.withUnsafeBytes { bytes in
                _ = snack_reply(engine, UInt64(request), Int32(status), bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
            }
        }
    }

    private let pointer: OpaquePointer
    private let receiver: Unmanaged<Receiver>

    init(data: URL, cache: URL, services: Services = Services(), deliver: @escaping @Sendable (Event) -> Void) throws {
        guard snack_abi_version() == SNACK_ABI_VERSION else { throw Failure(message: "The app and its engine do not fit together.") }
        let config: JSON = .object(["data_dir": .text(data.path), "cache_dir": .text(cache.path), "log": "info"])
        let encoded = try JSONEncoder().encode(config)
        let receiver = Unmanaged.passRetained(Receiver(services: services, deliver: deliver))
        var message: UnsafeMutablePointer<UInt8>?
        var length = 0
        let pointer = encoded.withUnsafeBytes { bytes in
            snack_start(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, { context, kind, data, length in
                guard let context else { return }
                Engine.receive(Unmanaged<Receiver>.fromOpaque(context).takeUnretainedValue(), Int(kind),
                               Data(bytes: data ?? UnsafePointer(bitPattern: 1)!, count: data == nil ? 0 : length))
            }, receiver.toOpaque(), &message, &length)
        }
        receiver.takeUnretainedValue().start(pointer)
        guard let pointer else {
            receiver.release()
            defer { snack_bytes_free(message, length) }
            throw Failure(message: message.map { String(decoding: UnsafeBufferPointer(start: $0, count: length), as: UTF8.self) } ?? "Snack could not start.")
        }
        (self.pointer, self.receiver) = (pointer, receiver)
    }

    func send(_ action: String, _ fields: [String: JSON] = [:]) {
        var fields = fields
        fields["a"] = .text(action)
        send(.object(fields))
    }

    func send(_ action: JSON) {
        guard let data = try? JSONEncoder().encode(action) else { return }
        let result = data.withUnsafeBytes { snack_send(pointer, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
        // Never log the action: it can hold a password or a message.
        if Int(result) != SNACK_OK { Engine.log.error("An action was refused: \(result)") }
    }

    /// Waits until the engine has saved and disconnected; nothing may use it
    /// afterwards. Never on the main thread: it can take some seconds.
    func shutDown() {
        let held = receiver.takeUnretainedValue()
        snack_stop(pointer)
        // On its way out the engine may still ask for something, so requests
        // are answered until it has ended.
        held.running.wait()
        held.requests.sync(flags: .barrier) { held.engine = nil }
        snack_free(pointer)
        receiver.release()
    }

    static let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "snack", category: "engine")

    // MARK: Events, on any thread

    private struct Secret: Decodable { let request: Int; let service: String; let user: String; let secret: String? }
    private struct Lookup: Decodable { let request: Int; let name: String }
    private struct Text: Decodable { let text: String }
    private struct Link: Decodable { let url: String }
    private struct Stopped: Decodable { let error: String? }
    private struct Line: Decodable { let level: Int; let target: String; let text: String }

    private static func receive(_ receiver: Receiver, _ kind: Int, _ data: Data) {
        let decoder = JSONDecoder()
        do {
            switch kind {
            case 1: receiver.deliver(.session(try decoder.decode(Session.self, from: data)))
            case 2: receiver.deliver(.sidebar(try decoder.decode(Sidebar.self, from: data)))
            case 3: receiver.deliver(.conversation(try decoder.decode(Conversation.self, from: data)))
            case 4: receiver.deliver(.transcript(try decoder.decode(TranscriptUpdate.self, from: data)))
            case 5: receiver.deliver(.members(try decoder.decode(Members.self, from: data)))
            case 6: receiver.deliver(.composer(try decoder.decode(ComposerUpdate.self, from: data)))
            case 7: receiver.deliver(.find(try decoder.decode(Find.self, from: data)))
            case 8: receiver.deliver(.notify(try decoder.decode(Alert.self, from: data)))
            case 9: receiver.deliver(.openURL(try decoder.decode(Link.self, from: data).url))
            case 10: receiver.deliver(.copy(try decoder.decode(Text.self, from: data).text))
            case 11: receiver.deliver(.scroll(try decoder.decode(ScrollTarget.self, from: data)))
            case 12: write(try decoder.decode(Line.self, from: data))
            case 13:
                defer { receiver.running.leave() }
                receiver.deliver(.stopped(try decoder.decode(Stopped.self, from: data).error))
            case 20, 21, 22:
                let question = try decoder.decode(Secret.self, from: data)
                receiver.requests.async {
                    let what: Secrets.Request.What = kind == 20 ? .get : kind == 21 ? .set(question.secret ?? "") : .delete
                    let answer = receiver.services.secret(.init(service: question.service, user: question.user, what: what))
                    switch answer {
                    case .done(let secret): receiver.reply(question.request, 0, Data((secret ?? "").utf8))
                    case .notFound: receiver.reply(question.request, 1)
                    case .failed(let reason): receiver.reply(question.request, 2, Data(reason.utf8))
                    }
                }
            case 23:
                let question = try decoder.decode(Lookup.self, from: data)
                receiver.requests.async {
                    receiver.services.lookup(question.name) { records in
                        let answer = records.flatMap { try? JSONEncoder().encode($0) }
                        // The engine may be gone when DNS answers late.
                        receiver.requests.async { receiver.reply(question.request, answer == nil ? 2 : 0, answer ?? Data()) }
                    }
                }
            default: break
            }
        } catch {
            // The error can quote the data, which is private.
            log.error("Event \(kind) could not be read: \(String(describing: error), privacy: .private)")
            if kind < 12 { receiver.deliver(.unreadable) }
        }
    }

    private static func write(_ line: Line) {
        let level: OSLogType = switch line.level { case 1: .error; case 2: .default; case 3: .info; default: .debug }
        // Lines can name people and rooms.
        log.log(level: level, "\(line.target, privacy: .public): \(line.text, privacy: .private)")
    }
}

extension TranscriptUpdate: @unchecked Sendable {}
