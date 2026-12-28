import Foundation
import Security

/// Passwords in the Keychain, readable once the phone was unlocked after a
/// start and never copied to another device or a backup.
enum Secrets {
    struct Request: Sendable {
        enum What: Sendable { case get, set(String), delete }
        let service: String
        let user: String
        let what: What
    }

    enum Answer: Sendable, Equatable { case done(String?), notFound, failed(String) }

    @Sendable static func answer(_ request: Request) -> Answer {
        let item: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: request.service, kSecAttrAccount: request.user]
        switch request.what {
        case .get:
            var result: CFTypeRef?
            let query = item.merging([kSecReturnData: true, kSecMatchLimit: kSecMatchLimitOne]) { $1 }
            let status = SecItemCopyMatching(query as CFDictionary, &result)
            guard status == errSecSuccess else { return failure(status) }
            guard let data = result as? Data, let secret = String(data: data, encoding: .utf8) else { return .failed("The saved password is damaged.") }
            return .done(secret)
        case .set(let secret):
            let content: [CFString: Any] = [
                kSecValueData: Data(secret.utf8), kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            ]
            var status = SecItemUpdate(item as CFDictionary, content as CFDictionary)
            if status == errSecItemNotFound { status = SecItemAdd(item.merging(content) { $1 } as CFDictionary, nil) }
            return status == errSecSuccess ? .done(nil) : failure(status)
        case .delete:
            let status = SecItemDelete(item as CFDictionary)
            return status == errSecSuccess ? .done(nil) : failure(status)
        }
    }

    private static func failure(_ status: OSStatus) -> Answer {
        if status == errSecItemNotFound { return .notFound }
        return .failed(SecCopyErrorMessageString(status, nil) as String? ?? "Keychain error \(status)")
    }
}
