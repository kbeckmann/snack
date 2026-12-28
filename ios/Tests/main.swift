// Tests for the parts of the app that need no screen. They run on the Mac,
// against the real engine, in a new folder and without a login:
//   sh ios/test.sh
import Foundation

setvbuf(stdout, nil, _IONBF, 0)
var failures = 0
@MainActor func check(_ what: @autoclosure () -> Bool, _ name: String, line: Int = #line) {
    if !what() { failures += 1; print("line \(line): failed: \(name)") }
}

// MARK: Panels

let phone = PanelLayout(size: CGSize(width: 390, height: 800), hasRight: true)
check(phone.offset(at: .left) == 334 && phone.offset(at: .right) == -318, "a strip of the chat stays visible")
check(phone.frames(offset: 0).center == CGRect(x: 0, y: 0, width: 390, height: 800), "the chat covers the screen")
check(phone.frames(offset: 334).left.minX == 0 && phone.frames(offset: -318).right.maxX == 390, "open panels sit at the edges")
check(phone.drag(from: .left, by: -900) == 0 && phone.drag(from: .right, by: 900) == 0, "one drag closes one panel, and opens no other")
check(!phone.canDrag(from: .left, by: 1) && phone.canDrag(from: .left, by: -1), "an open panel only closes")
check(phone.rest(from: .center, at: 30, velocity: 1500) == .left, "a flick opens")
check(phone.rest(from: .center, at: 100, velocity: 0) == .center && phone.rest(from: .center, at: 200, velocity: 0) == .left, "a slow drag goes to the nearest place")
check(phone.rest(from: .left, at: 300, velocity: -4000) == .center, "a hard flick stops at the chat")
check(phone.rest(from: .center, at: -30, velocity: -1500) == .right, "the right panel opens too")
let chat = PanelLayout(size: CGSize(width: 390, height: 800), hasRight: false)
check(!chat.canDrag(from: .center, by: -1) && chat.valid(.right) == .center, "a direct chat has no right panel")
let tablet = PanelLayout(size: CGSize(width: 820, height: 1100), hasRight: true)
check(tablet.valid(.left) == .center && tablet.valid(.right) == .right && !tablet.canDrag(from: .center, by: 1), "a tablet pins the list")
check(tablet.frames(offset: 0).center == CGRect(x: 300, y: 0, width: 520, height: 1100), "the chat is beside the list")
let wide = PanelLayout(size: CGSize(width: 1194, height: 834), hasRight: true)
let beside = wide.frames(offset: 0)
check(wide.valid(.right) == .center && beside.left.maxX == beside.center.minX && beside.center.maxX == beside.right.minX && beside.right.maxX == 1194, "a wide screen shows all three")
let turned = PanelLayout(size: CGSize(width: 932, height: 430), hasRight: true, leftInset: 62, rightInset: 62)
check(turned.leftWidth == 362 && turned.rightWidth == 382 && turned.frames(offset: 0).center.minX == 362, "panels make room for the camera")

// MARK: Scrolling

let rows = RowPositions(heights: [10, 20, 30, 40])
check(rows.total == 100 && rows.row(at: 0) == 0 && rows.row(at: 10) == 1 && rows.row(at: 29.9) == 1 && rows.row(at: 500) == 3, "rows are found by position")
check(rows.rows(from: 10, to: 35) == 1..<3 && rows.rows(from: 200, to: 300).isEmpty && rows.rows(from: -50, to: 0).isEmpty, "visible rows")
check(rows.lead(in: 150) == 50 && rows.end(in: 150) == 0 && rows.end(in: 60) == 40 && rows.clamp(70, in: 60) == 40, "short lists sit at the bottom")
let footed = RowPositions(heights: [10, 20, 30, 40], foot: 8)
check(footed.total == 108 && footed.end(in: 60) == 48 && footed.lead(in: 150) == 42 && footed.rows(from: 48, to: 108) == 2..<4, "space below the last row")
check(RowPositions().row(at: 0) == nil && RowPositions().rows(from: 0, to: 10).isEmpty, "an empty list")
let anchor = ScrollAnchor(keys: ["a", "b", "c", "d"], positions: rows, offset: 15, height: 30)
let grown = RowPositions(heights: [100, 7, 10, 20, 30, 40])
check(anchor.offset(keys: ["x": 0, "y": 1, "a": 2, "b": 3, "c": 4, "d": 5], positions: grown, height: 30) == 122, "older rows above move nothing")
check(anchor.offset(keys: ["c": 0], positions: RowPositions(heights: [30, 300]), height: 30) == 0, "a removed row hands over to the next")
let top = ScrollAnchor(keys: ["older", "day", "m1", "m2"], positions: rows, offset: 0, height: 80) { $0 < 2 }
check(top.offset(keys: ["older": 0, "day": 1, "m0": 2, "m1": 3, "m2": 4], positions: RowPositions(heights: [10, 20, 500, 30, 40]), height: 80) == 500,
      "messages stay in place when older ones arrive below their day")
check(anchor.offset(keys: [:], positions: grown, height: 30) == nil, "nothing left to hold on to")

// MARK: Events

func decode<T: Decodable>(_ type: T.Type, _ text: String) -> T? { try? JSONDecoder().decode(type, from: Data(text.utf8)) }
func message(_ key: String, links: String = "[]") -> String {
    #"{"k":"\#(key)","t":"message","id":5,"head":true,"from":"alice","service":false,"me":false,"initials":"A","color":3,"time":1000,"body":"👋 https://example.org","links":\#(links),"images":[{"url":"https://example.org","path":"/a","width":3,"height":2}],"mention":false,"mentions":[],"badge":null,"failed":false,"hit":0,"later":1}"#
}
let row = decode(Row.self, message("m5", links: "[[3,19],[3,99],[-1,2],[4],[22,1],[9223372036854775807,1]]"))
check(row?.links == [NSRange(location: 3, length: 19)] && row?.images.first?.width == 3, "only sound ranges pass")
check(decode(Row.self, #"{"k":"d","t":"day","time":5}"#)?.kind == .day, "a day")
check(decode(TranscriptUpdate.self, #"{"view":1,"base":0,"revision":1,"count":1,"segments":[{"rows":[{"k":"d","t":"what"}]}]}"#) == nil, "an unknown row is refused")
let button = decode(EngineButton.self, #"{"title":"Go","action":{"a":"x","n":3,"b":true,"l":[null,"é"]}}"#)
check(button?.action == .object(["a": "x", "n": 3, "b": true, "l": .list([.null, "é"])]), "actions are kept as they are")

func update(_ text: String) -> TranscriptUpdate { decode(TranscriptUpdate.self, text)! }
var transcript = Transcript()
check(transcript.apply(update(#"{"view":1,"base":0,"revision":1,"count":2,"segments":[{"rows":[{"k":"d","t":"day","time":5},\#(message("a"))]}]}"#)), "a first transcript")
check(transcript.apply(update(#"{"view":1,"base":1,"revision":2,"count":3,"segments":[[1,1],{"rows":[\#(message("b"))]},[0,1]]}"#)), "a change")
check(transcript.rows.map(\.key) == ["a", "b", "d"], "copied and new rows")
for bad in [#"{"view":1,"base":1,"revision":3,"count":0,"segments":[]}"#, #"{"view":2,"base":2,"revision":3,"count":0,"segments":[]}"#,
    #"{"view":1,"base":2,"revision":3,"count":4,"segments":[[0,4]]}"#, #"{"view":1,"base":2,"revision":3,"count":2,"segments":[[0,1]]}"#,
    #"{"view":1,"base":2,"revision":3,"count":1,"segments":[[-1,1]]}"#, #"{"view":1,"base":2,"revision":3,"count":1,"segments":[[9223372036854775807,1]]}"#] {
    check(!transcript.apply(update(bad)) && transcript.rows.count == 3, "refused: \(bad)")
}
check(transcript.apply(update(#"{"view":2,"base":0,"revision":3,"count":0,"segments":[]}"#)) && transcript.rows.isEmpty, "another conversation")

// MARK: DNS

let srv = Data([0, 5, 0, 10, 0x14, 0x66, 4] + Array("xmpp".utf8) + [7] + Array("example".utf8) + [3] + Array("org".utf8) + [0])
check(Resolver.parse(srv) == .init(host: "xmpp.example.org.", port: 5222, priority: 5, weight: 10), "an SRV record")
check(Resolver.parse(Data([0, 0, 0, 0, 0, 0, 0]))?.host == ".", "no such service")
for length in 0..<srv.count { check(Resolver.parse(srv.prefix(length)) == nil, "cut after \(length)") }

// MARK: The engine

final class Log: @unchecked Sendable {
    private let lock = NSCondition()
    private var events: [Engine.Event] = []
    private var asked: [String] = []
    func add(_ event: Engine.Event) { lock.withLock { events.append(event); lock.broadcast() } }
    func ask(_ text: String) { lock.withLock { asked.append(text); lock.broadcast() } }
    var questions: [String] { lock.withLock { asked } }
    func waitForQuestion(_ text: String) -> Bool {
        lock.withLock {
            let end = Date(timeIntervalSinceNow: 15)
            while !asked.contains(text) { if !lock.wait(until: end) { return false } }
            return true
        }
    }
    func wait(_ name: String, _ matches: (Engine.Event) -> Bool) -> Bool {
        lock.withLock {
            let end = Date(timeIntervalSinceNow: 15)
            while !events.contains(where: matches) { if !lock.wait(until: end) { print("no event: \(name)"); return false } }
            events.removeAll()
            return true
        }
    }
}

let folder = URL(filePath: CommandLine.arguments[1])
try FileManager.default.createDirectory(at: folder.appending(path: "data"), withIntermediateDirectories: true)
try Data("jid = \"me@chat.invalid\"\n".utf8).write(to: folder.appending(path: "data/config.toml"))
let log = Log()
let services = Engine.Services(
    secret: { request in
        log.ask("\(request.what) \(request.service) \(request.user)")
        if case .get = request.what { return .done("saved päss") }
        return .notFound
    },
    lookup: { name, done in
        log.ask(name)
        DispatchQueue.global().asyncAfter(deadline: .now() + 0.05) { done([.init(host: ".", port: 0, priority: 0, weight: 0)]) }
    })
func session(_ matches: @escaping (Session) -> Bool) -> (Engine.Event) -> Bool {
    { if case .session(let session) = $0 { matches(session) } else { false } }
}
do {
    let engine = try Engine(data: folder.appending(path: "data"), cache: folder.appending(path: "cache"), services: services) { log.add($0) }
    // A saved login unlocks, looks for its server, fails and says so.
    check(log.wait("connecting", session { $0.phase == .connecting }), "the saved login is used")
    check(log.waitForQuestion("_xmpp-client._tcp.chat.invalid."), "the server is looked up")
    engine.send("cancel_login")
    check(log.wait("login", session { $0.phase == .login && $0.login.jid == "me@chat.invalid" }), "back to the login")
    engine.send("login", ["jid": "me@chat.invalid", "password": "p\"\\ä", "remember": true])
    check(log.wait("an error", session { $0.login.error?.contains("unavailable") == true }), "a login reports its error")
    engine.send("nonsense")
    engine.send("forget_login")
    check(log.wait("forgotten", session { !$0.login.saved }), "the login is forgotten")
    check(log.questions.contains { $0.hasPrefix("delete snack") }, "its password is deleted")
    DispatchQueue.concurrentPerform(iterations: 8) { _ in for _ in 0..<200 { engine.send("covered", ["covered": true]); engine.send("covered", ["covered": false]) } }
    engine.shutDown()
    check(log.wait("stopped", { if case .stopped(nil) = $0 { true } else { false } }), "a clean end")
    let again = try Engine(data: folder.appending(path: "data"), cache: folder.appending(path: "cache"), services: services) { log.add($0) }
    do {
        _ = try Engine(data: folder, cache: folder, services: services) { _ in }
        check(false, "two engines at once")
    } catch { check(error.localizedDescription.contains("already running"), "a second engine is refused") }
    again.shutDown()
} catch { check(false, "\(error)") }

print(failures == 0 ? "App logic: ok" : "App logic: \(failures) failed")
exit(failures == 0 ? 0 : 1)
