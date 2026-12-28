import Foundation

// What the engine sends; see docs/mobile.md. Fields it adds later are ignored.

struct EngineButton: Decodable, Equatable, Hashable {
    let title: String
    let action: JSON

    static func == (a: Self, b: Self) -> Bool { a.title == b.title && a.action == b.action }
    func hash(into hasher: inout Hasher) { hasher.combine(title) }
}

struct Notice: Decodable, Equatable, Identifiable {
    let id: String
    let text: String
    let danger: Bool
    let buttons: [EngineButton]
}

struct Session: Decodable, Equatable {
    enum Phase: String, Decodable { case login, connecting, connected, closing }

    struct Login: Decodable, Equatable {
        var jid = ""
        var remember = true
        /// The settings could not be read, so nothing may replace them yet.
        var blocked = false
        var unlocking = false
        var saved = false
        var error: String?
        /// The server refused the password.
        var retype = false
        var messages: [String] = []
        var buttons: [EngineButton] = []
    }

    struct Join: Decodable, Equatable {
        var joining = false
        var error: String?
    }

    var phase = Phase.connecting
    var jid = ""
    var name = ""
    var initials = ""
    var color = 0
    var reconnecting = false
    var login = Login()
    var join = Join()
    var notices: [Notice] = []
}

struct Sidebar: Decodable, Equatable {
    struct Row: Decodable, Equatable, Identifiable {
        enum Kind: String, Decodable { case room, chat, pending, earlier }
        let jid: String
        let title: String
        let kind: Kind
        let unread: Bool
        let active: Bool
        let initials: String
        let color: Int
        let detail: String?
        let failed: Bool?
        let time: Int?
        var id: String { jid }
    }

    struct Group: Decodable, Equatable, Identifiable {
        enum Kind: String, Decodable { case rooms, chats, earlier }
        let id: String
        let title: String
        let kind: Kind
        let rows: [Row]
    }

    var server = ""
    var groups: [Group] = []
    var unread = 0
}

struct Conversation: Decodable, Equatable {
    enum Kind: String, Decodable { case none, room, chat }

    /// Counts opened conversations. Actions about one carry it.
    var view = 0
    var kind = Kind.none
    var jid: String?
    var title = ""
    var detail = ""
    var notices: [String]?
    var initials: String?
    var color: Int?
    var placeholder: String?
    var members: Int?
}

struct Members: Decodable, Equatable {
    struct Member: Decodable, Equatable, Identifiable {
        enum Presence: String, Decodable { case online, away, busy }
        let name: String
        let initials: String
        let color: Int
        let presence: Presence
        let detail: String?
        let me: Bool
        let jid: String?
        var id: String { name }
    }

    var view = 0
    var members: [Member] = []
}

struct ComposerUpdate: Decodable, Equatable {
    let view: Int
    let seq: Int
    let text: String
    let cursor: Int
}

struct Find: Decodable, Equatable {
    var open = false
    var query: String?
    var all: Bool?
    var result: String?
    var count: Int?
    var error: String?
}

struct Alert: Decodable, Equatable {
    let conversation: String
    let title: String
    let body: String
}

struct ScrollTarget: Decodable, Equatable {
    let view: Int
    let to: String
    let row: String?
    let token: String?
}

/// One line of the transcript.
struct Row: Decodable, Equatable, Identifiable {
    enum Kind: String, Decodable { case message, event, day, older, new, history }

    struct Image: Decodable, Equatable {
        let url: String
        let path: String
        let width: Int
        let height: Int
    }

    let key: String
    let kind: Kind
    var id: String { key }
    var time = 0
    var text = ""
    // The rest is for messages.
    var message = 0
    var head = false
    var from = ""
    var service = false
    var me = false
    var initials = ""
    var color = 0
    var links: [NSRange] = []
    var mentions: [NSRange] = []
    var images: [Image] = []
    var mention = false
    var badge: String?
    var failed = false
    var hit = 0

    private enum CodingKeys: String, CodingKey {
        case key = "k", kind = "t", time, text, body, message = "id", head, from, service, me, initials, color, links, mentions, images
        case mention, badge, failed, hit
    }

    init(key: String, kind: Kind) { (self.key, self.kind) = (key, kind) }

    init(from decoder: Decoder) throws {
        let row = try decoder.container(keyedBy: CodingKeys.self)
        key = try row.decode(String.self, forKey: .key)
        kind = try row.decode(Kind.self, forKey: .kind)
        time = try row.decodeIfPresent(Int.self, forKey: .time) ?? 0
        guard kind == .message else {
            text = try row.decodeIfPresent(String.self, forKey: .text) ?? ""
            return
        }
        text = try row.decode(String.self, forKey: .body)
        message = try row.decode(Int.self, forKey: .message)
        head = try row.decode(Bool.self, forKey: .head)
        from = try row.decode(String.self, forKey: .from)
        service = try row.decode(Bool.self, forKey: .service)
        me = try row.decode(Bool.self, forKey: .me)
        initials = try row.decode(String.self, forKey: .initials)
        color = try row.decode(Int.self, forKey: .color)
        let length = text.utf16.count
        links = Row.ranges(try row.decode([[Int]].self, forKey: .links), length: length)
        mentions = Row.ranges(try row.decode([[Int]].self, forKey: .mentions), length: length)
        images = try row.decode([Image].self, forKey: .images)
        mention = try row.decode(Bool.self, forKey: .mention)
        badge = try row.decodeIfPresent(String.self, forKey: .badge)
        failed = try row.decode(Bool.self, forKey: .failed)
        hit = try row.decode(Int.self, forKey: .hit)
    }

    /// Text attributes outside the text would crash, so only sound ranges pass.
    private static func ranges(_ pairs: [[Int]], length: Int) -> [NSRange] {
        pairs.compactMap { pair in
            guard pair.count == 2, pair[0] >= 0, pair[1] > 0, pair[0] <= length, pair[1] <= length - pair[0] else { return nil }
            return NSRange(location: pair[0], length: pair[1])
        }
    }
}

/// The transcript as changes to the one before.
struct TranscriptUpdate: Decodable {
    enum Segment: Decodable {
        case copy(start: Int, count: Int)
        case rows([Row])

        private enum CodingKeys: String, CodingKey { case rows }

        init(from decoder: Decoder) throws {
            if let object = try? decoder.container(keyedBy: CodingKeys.self) {
                self = .rows(try object.decode([Row].self, forKey: .rows))
            } else {
                var range = try decoder.unkeyedContainer()
                self = .copy(start: try range.decode(Int.self), count: try range.decode(Int.self))
            }
        }
    }

    let view: Int
    /// The revision this changes; 0 starts from nothing.
    let base: Int
    let revision: Int
    let count: Int
    let segments: [Segment]
}

/// The transcript the app has.
struct Transcript {
    private(set) var view = 0
    private(set) var revision = 0
    private(set) var rows: [Row] = []

    /// False if the update does not fit; then everything must be sent again.
    mutating func apply(_ update: TranscriptUpdate) -> Bool {
        let old = update.base == 0 ? [] : rows
        guard update.base == 0 || (update.base == revision && update.view == view) else { return false }
        var new: [Row] = []
        new.reserveCapacity(max(0, min(update.count, 100_000)))
        for segment in update.segments {
            switch segment {
            case .copy(let start, let count):
                guard start >= 0, count >= 0, start <= old.count, count <= old.count - start else { return false }
                new.append(contentsOf: old[start..<start + count])
            case .rows(let rows): new.append(contentsOf: rows)
            }
        }
        guard new.count == update.count else { return false }
        (view, revision, rows) = (update.view, update.revision, new)
        return true
    }
}
