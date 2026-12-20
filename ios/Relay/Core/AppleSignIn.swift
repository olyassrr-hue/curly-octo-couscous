import CryptoKit
import Foundation

/// Helpers for Sign in with Apple.
///
/// The app makes a random nonce, Apple signs the SHA-256 of it, and Supabase
/// checks the pair. The raw nonce goes to the core together with the token.
enum AppleSignIn {
    /// A random string Apple signs. It stops a stolen token from being reused.
    static func randomNonce(length: Int = 32) -> String {
        let charset = Array("0123456789ABCDEFGHIJKLMNOPQRSTUVXYZabcdefghijklmnopqrstuvwxyz-._")
        var bytes = [UInt8](repeating: 0, count: length)
        let status = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        guard status == errSecSuccess else {
            return UUID().uuidString.replacingOccurrences(of: "-", with: "")
        }
        return String(bytes.map { charset[Int($0) % charset.count] })
    }

    static func sha256(_ text: String) -> String {
        SHA256.hash(data: Data(text.utf8))
            .map { String(format: "%02x", $0) }
            .joined()
    }

    /// The address Apple put in the identity token, when it is there.
    static func email(in idToken: String) -> String? {
        let parts = idToken.split(separator: ".")
        guard parts.count > 1 else { return nil }
        var payload = String(parts[1])
            .replacingOccurrences(of: "-", with: "+")
            .replacingOccurrences(of: "_", with: "/")
        while payload.count % 4 != 0 {
            payload.append("=")
        }
        guard let data = Data(base64Encoded: payload),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return nil
        }
        return object["email"] as? String
    }

    /// A name other people can read, from the address Apple shares once.
    static func name(from email: String?) -> String {
        guard let local = email?.split(separator: "@").first, !local.isEmpty else {
            return ""
        }
        return String(local.prefix(32))
    }
}
