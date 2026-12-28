import Foundation
import dnssd

/// SRV lookups through the system's resolver, which knows the nameservers of
/// the current network and VPN.
enum Resolver {
    struct Record: Codable, Equatable, Sendable {
        let host: String
        let port: Int
        let priority: Int
        let weight: Int
    }

    /// One lookup. Everything in it happens on `queue`.
    private final class Query: @unchecked Sendable {
        let queue = DispatchQueue(label: "snack.dns")
        var service: DNSServiceRef?
        var records: [Record] = []
        var done: (@Sendable ([Record]?) -> Void)?

        func finish(_ records: [Record]?) {
            guard let done else { return }
            self.done = nil
            // No callback comes after this, so it can give up its hold on self.
            if let service { DNSServiceRefDeallocate(service); self.service = nil }
            done(records)
        }
    }

    /// Calls `done` once, on a queue of its own: with the records, with none
    /// if there are none, or with nil if nobody answered.
    @Sendable static func lookup(_ name: String, done: @escaping @Sendable ([Record]?) -> Void) {
        let query = Query()
        query.queue.async {
            query.done = done
            // Without this flag, "no such record" is never reported.
            let flags = DNSServiceFlags(kDNSServiceFlagsReturnIntermediates)
            let error = DNSServiceQueryRecord(&query.service, flags, 0, name, UInt16(kDNSServiceType_SRV), UInt16(kDNSServiceClass_IN),
                { _, flags, _, error, _, type, _, length, data, _, context in
                    guard let context else { return }
                    let found = Unmanaged<Query>.fromOpaque(context).takeUnretainedValue()
                    guard error == kDNSServiceErr_NoError else { return found.finish(error == kDNSServiceErr_NoSuchRecord ? [] : nil) }
                    // An alias on the way to the records.
                    guard type == UInt16(kDNSServiceType_SRV) else { return }
                    if flags & DNSServiceFlags(kDNSServiceFlagsAdd) != 0, let data,
                       let record = Resolver.parse(Data(bytes: data, count: Int(length))) { found.records.append(record) }
                    if flags & DNSServiceFlags(kDNSServiceFlagsMoreComing) == 0 { found.finish(found.records) }
                }, Unmanaged.passUnretained(query).toOpaque())
            guard error == kDNSServiceErr_NoError, let service = query.service,
                  DNSServiceSetDispatchQueue(service, query.queue) == kDNSServiceErr_NoError else { return query.finish(nil) }
            // Also keeps the query alive until it has finished.
            query.queue.asyncAfter(deadline: .now() + 8) { query.finish(nil) }
        }
    }

    /// Reads a record's content: three numbers and an uncompressed name.
    static func parse(_ data: Data) -> Record? {
        let bytes = [UInt8](data)
        guard bytes.count >= 7 else { return nil }
        let number = { (at: Int) in Int(bytes[at]) << 8 | Int(bytes[at + 1]) }
        var labels: [String] = []
        var at = 6
        while true {
            guard at < bytes.count else { return nil }
            let length = Int(bytes[at])
            if length == 0 { break }
            guard length < 64, at + 1 + length <= bytes.count else { return nil }
            labels.append(String(decoding: bytes[at + 1..<at + 1 + length], as: UTF8.self))
            at += 1 + length
        }
        return Record(host: labels.joined(separator: ".") + ".", port: number(4), priority: number(0), weight: number(2))
    }
}
