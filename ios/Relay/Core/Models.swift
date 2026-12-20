import Foundation

// Swift mirrors of the JSON snapshots from `relay-core` (serde camelCase).

/// The signed-in person on this phone.
struct SessionInfo: Codable, Equatable, Identifiable {
    let userId: String
    let displayName: String
    let projectUrl: String
    let deviceId: String

    var id: String { userId }
    var initials: String { String(displayName.prefix(2)).uppercased() }
}

/// Answer to `bootstrap`: what the core restored from disk.
struct BootstrapResponse: Codable {
    let configured: Bool
    let authenticated: Bool
    let session: SessionInfo?
    let rooms: [RoomSummary]
}

struct RoomSummary: Codable, Identifiable, Equatable {
    let id: String
    let name: String
    var topic: String?
    var isPrivate: Bool
    var isSpace: Bool
    var inviteCode: String
    var memberCount: Int
    var lastMessage: String?
    var lastActivity: String?

    var activityDate: Date { RelayDate.parse(lastActivity) ?? .distantPast }
}

struct MemberSummary: Codable, Identifiable, Equatable {
    let userId: String
    let displayName: String
    var isOwn: Bool = false

    var id: String { userId }
    var initials: String { String(displayName.prefix(2)).uppercased() }
}

enum SendState: String, Codable {
    case sending
    case sent
    case failed
}

/// What a message carries besides words: nothing, one picture or one voice
/// note. The file lives in the private Supabase bucket `chat-media`.
enum MediaKind: String, Codable {
    case text
    case image
    case audio
}

struct ChatMessage: Codable, Identifiable, Equatable {
    let id: String
    let clientMsgId: String
    let roomId: String
    let authorId: String
    let authorName: String
    let body: String
    let createdAt: String
    var sendState: SendState
    var mediaKind: String = MediaKind.text.rawValue
    var mediaPath: String?
    var mediaDurationMs: Int?
    /// MIME type, such as `image/jpeg`. Older rows have none.
    var mediaType: String?
    /// File name on the sender's phone. Older rows have none.
    var mediaName: String?
    /// A ready link, when the row carries one.
    var mediaUrl: String?

    private static let imageEndings = [".jpg", ".jpeg", ".png", ".heic", ".webp"]
    private static let audioEndings = [".m4a", ".mp4", ".aac", ".caf", ".wav"]

    var date: Date { RelayDate.parse(createdAt) ?? .distantPast }

    /// Path inside the storage bucket, when the row has one.
    var mediaFile: String? {
        guard let path = mediaPath?.trimmingCharacters(in: .whitespacesAndNewlines),
              !path.isEmpty else { return nil }
        return path
    }

    /// What the row carries. When `media_kind` is missing or says `text` but a
    /// file is there, the MIME type and the file name decide.
    var kind: MediaKind {
        let stated = MediaKind(rawValue: mediaKind.trimmingCharacters(in: .whitespaces).lowercased())
        if let stated, stated != .text { return stated }
        guard let file = mediaFile else { return stated ?? .text }
        let type = (mediaType ?? "").lowercased()
        let name = (mediaName ?? file).lowercased()
        if type.hasPrefix("image/") || Self.imageEndings.contains(where: name.hasSuffix) {
            return .image
        }
        if type.hasPrefix("audio/") || Self.audioEndings.contains(where: name.hasSuffix) {
            return .audio
        }
        return stated ?? .text
    }

    var isImage: Bool { kind == .image && mediaFile != nil }
    var isAudio: Bool { kind == .audio && mediaFile != nil }
    /// A row points at a file, but nothing says what kind it is.
    var isUnknownFile: Bool { kind == .text && mediaFile != nil }

    /// Shown at once from the row, before any file is fetched.
    var durationText: String {
        let seconds = max(0, (mediaDurationMs ?? 0) / 1000)
        return String(format: "%d:%02d", seconds / 60, seconds % 60)
    }
}

struct RoomView: Codable {
    let roomId: String
    let messages: [ChatMessage]
    let members: [MemberSummary]
}

enum SyncPhase: String, Codable {
    case offline
    case connecting
    case connected
    case error

    var label: String {
        switch self {
        case .offline: return "Offline"
        case .connecting: return "Connecting"
        case .connected: return "Live"
        case .error: return "Connection lost"
        }
    }
}

enum RelayError: LocalizedError {
    case message(String)

    var errorDescription: String? {
        switch self {
        case .message(let text): return text
        }
    }
}

/// Reads the timestamps Supabase sends back. Some rows carry microseconds,
/// some do not, so both forms are tried.
enum RelayDate {
    private static let withFraction: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter
    }()

    private static let plain: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime]
        return formatter
    }()

    static func parse(_ text: String?) -> Date? {
        guard let text, !text.isEmpty else { return nil }
        return withFraction.date(from: text) ?? plain.date(from: text)
    }
}
