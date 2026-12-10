// Prints the public half of a Sparkle update key, from a file holding its private half as Sparkle's
// `generate_keys -x` writes it (base64). The release script compares it with the app's SPARKLE_PUBLIC_KEY
// on a machine whose keychain does not hold the key, so a release is never signed with a key that
// installed copies would refuse.
//
// Sparkle 2 writes the 32-byte seed, from which the public key is worked out. A key made by an older
// Sparkle is 96 bytes: a 64-byte expanded secret (not the seed) and then the public key, which is read as
// it is. Any other length is refused.
//
// Usage: swift sparkle-public-key.swift <private-key-file>
import CryptoKit
import Foundation

/// The public key of `key`, a 96-byte key of an older Sparkle or a 32-byte seed; nil for any other length.
func publicKey(of key: Data) -> Data? {
    switch key.count {
    case 96:
        return key.suffix(32)
    case 32:
        return try? Curve25519.Signing.PrivateKey(rawRepresentation: key).publicKey.rawRepresentation
    default:
        return nil
    }
}

let arguments = CommandLine.arguments
guard arguments.count == 2,
      let text = try? String(contentsOfFile: arguments[1], encoding: .utf8),
      let key = Data(base64Encoded: text.trimmingCharacters(in: .whitespacesAndNewlines)),
      let publicKey = publicKey(of: key)
else {
    FileHandle.standardError.write(Data("usage: sparkle-public-key.swift <private-key-file> (base64, as generate_keys -x writes it)\n".utf8))
    exit(1)
}
print(Data(publicKey).base64EncodedString())
