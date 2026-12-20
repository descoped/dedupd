import CryptoKit
import Foundation
import LocalAuthentication
import Security

/// The owner's key for agreeing to a model the safety check forbids. The
/// daemon holds the public half and checks what it is given; this is the
/// private half, which signs only when the owner has authenticated.
protocol OverrideSigner: Sendable {
    /// The public key, as the hexadecimal of its 65-byte uncompressed point.
    /// Makes the key the first time, which asks for nothing.
    func publicKey() async throws -> String
    /// The hexadecimal of an ASN.1 DER ECDSA signature of `message` (over its
    /// SHA-256). `reason` is what the system's dialog says. Fails when the
    /// owner does not authenticate.
    func sign(_ message: String, reason: String) async throws -> String
}

enum OverrideSignerError: Error, Equatable {
    /// This Mac has no Secure Enclave.
    case noSecureEnclave
    /// The key is not there to sign with.
    case noKey
    /// The system refused to make or keep the key.
    case keychain(Int32)
    /// The owner did not authenticate.
    case notAuthenticated

    var message: String {
        switch self {
        case .noSecureEnclave: "This Mac has no Secure Enclave, so there is no key to agree with."
        case .noKey: "The key for agreeing to this is not on this Mac."
        case let .keychain(code): "The system would not keep the key (error \(code))."
        case .notAuthenticated: "The password or Touch ID was not given, so nothing was agreed to."
        }
    }
}

extension Data {
    var hexString: String { map { String(format: "%02x", $0) }.joined() }
}

/// The key in the Secure Enclave. It is made with the access control
/// `userPresence`: every signature asks for Touch ID, the Apple Watch or the
/// login password, and the key cannot leave the chip. Only an opaque
/// reference to it is kept, in the keychain, usable on this Mac alone.
struct SecureEnclaveSigner: OverrideSigner {
    private static let service = "io.descoped.dedupd.override-key"
    private static let account = "secure-enclave"

    func publicKey() async throws -> String {
        try await Task.detached {
            try Self.key(creating: true, context: nil).publicKey.x963Representation.hexString
        }.value
    }

    func sign(_ message: String, reason: String) async throws -> String {
        try await Task.detached {
            let context = LAContext()
            context.localizedReason = reason
            let key = try Self.key(creating: false, context: context)
            do {
                return try key.signature(for: Data(message.utf8)).derRepresentation.hexString
            } catch {
                // The dialog was cancelled, or authentication failed.
                throw OverrideSignerError.notAuthenticated
            }
        }.value
    }

    private static func key(creating: Bool, context: LAContext?) throws -> SecureEnclave.P256.Signing.PrivateKey {
        guard SecureEnclave.isAvailable else {
            throw OverrideSignerError.noSecureEnclave
        }
        if let blob = try stored() {
            return try SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: blob, authenticationContext: context)
        }
        guard creating else {
            throw OverrideSignerError.noKey
        }
        var failure: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, [.privateKeyUsage, .userPresence], &failure
        ) else {
            throw failure?.takeRetainedValue() ?? OverrideSignerError.keychain(errSecParam)
        }
        let key = try SecureEnclave.P256.Signing.PrivateKey(accessControl: access, authenticationContext: context)
        try store(key.dataRepresentation)
        return key
    }

    private static var identity: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
    }

    private static func stored() throws -> Data? {
        var query = identity
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        if status == errSecItemNotFound {
            return nil
        }
        guard status == errSecSuccess else {
            throw OverrideSignerError.keychain(status)
        }
        return found as? Data
    }

    private static func store(_ blob: Data) throws {
        var item = identity
        item[kSecValueData as String] = blob
        item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let status = SecItemAdd(item as CFDictionary, nil)
        guard status == errSecSuccess else {
            throw OverrideSignerError.keychain(status)
        }
    }
}

/// A key in software, for the canned daemon and the tests: it signs like the
/// real one and asks for nothing. It is made again for each run.
struct FixtureSigner: OverrideSigner {
    private let key = P256.Signing.PrivateKey()
    /// When set, signing fails as it does when the owner does not authenticate.
    var refuses = false

    func publicKey() async throws -> String {
        key.publicKey.x963Representation.hexString
    }

    func sign(_ message: String, reason _: String) async throws -> String {
        guard !refuses else {
            throw OverrideSignerError.notAuthenticated
        }
        return try key.signature(for: Data(message.utf8)).derRepresentation.hexString
    }
}
