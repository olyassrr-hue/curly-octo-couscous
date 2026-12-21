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

    private enum CodingKeys: String, CodingKey {
        case id
        case clientMsgId
        case roomId
        case authorId
        case authorName
        case body
        case createdAt
        case sendState
        case mediaKind
        case mediaPath
        case mediaDurationMs
        case mediaType
        case mediaName
        case mediaUrl
    }

    /// Reads a row that may miss any field. An old text row has no
    /// `media_kind`, a file row may have no words, and an old database may
    /// have no `media_url` or `media_type`. Only a row with no id is skipped,
    /// and that reason goes to the console.
    init(from decoder: Decoder) throws {
        let box = try decoder.container(keyedBy: CodingKeys.self)
        guard let id = Self.text(box, .id), !id.isEmpty else {
            throw DecodingError.dataCorruptedError(
                forKey: .id,
                in: box,
                debugDescription: "A message row has no id."
            )
        }
        self.id = id
        let client = Self.text(box, .clientMsgId) ?? ""
        self.clientMsgId = client.isEmpty ? id : client
        self.roomId = Self.text(box, .roomId) ?? ""
        self.authorId = Self.text(box, .authorId) ?? ""
        let name = Self.text(box, .authorName) ?? ""
        self.authorName = name.isEmpty ? "Someone" : name
        self.body = Self.text(box, .body) ?? ""
        self.createdAt = Self.text(box, .createdAt) ?? ""
        let state = (try? box.decodeIfPresent(SendState.self, forKey: .sendState)) ?? nil
        self.sendState = state ?? .sent
        let kind = Self.text(box, .mediaKind) ?? ""
        self.mediaKind = kind.isEmpty ? MediaKind.text.rawValue : kind.lowercased()
        self.mediaPath = Self.cleaned(Self.text(box, .mediaPath))
        self.mediaDurationMs = Self.number(box, .mediaDurationMs)
        self.mediaType = Self.cleaned(Self.text(box, .mediaType))
        self.mediaName = Self.cleaned(Self.text(box, .mediaName))
        self.mediaUrl = Self.cleaned(Self.text(box, .mediaUrl))
    }

    private static func text(
        _ box: KeyedDecodingContainer<CodingKeys>,
        _ key: CodingKeys
    ) -> String? {
        (try? box.decodeIfPresent(String.self, forKey: key)) ?? nil
    }

    /// Reads a length that may arrive as a number or as text.
    private static func number(
        _ box: KeyedDecodingContainer<CodingKeys>,
        _ key: CodingKeys
    ) -> Int? {
        if let value = (try? box.decodeIfPresent(Int.self, forKey: key)) ?? nil {
            return value
        }
        if let value = (try? box.decodeIfPresent(Double.self, forKey: key)) ?? nil {
            return Int(value.rounded())
        }
        if let text = text(box, key), let value = Double(text) {
            return Int(value.rounded())
        }
        return nil
    }

    private static func cleaned(_ value: String?) -> String? {
        guard let value else { return nil }
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private static let imageEndings = [
        "jpg", "jpeg", "png", "heic", "heif", "webp", "gif", "tiff",
    ]
    private static let audioEndings = [
        "m4a", "mp4", "aac", "caf", "wav", "mp3", "aiff", "ogg", "opus", "flac",
    ]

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
        let ending = RemoteFile.fileExtension(mediaName ?? file)
        if type.hasPrefix("image/") || Self.imageEndings.contains(ending) {
            return .image
        }
        if type.hasPrefix("audio/") || Self.audioEndings.contains(ending) {
            return .audio
        }
        return stated ?? .text
    }

    /// True when the row points at a file, by stored path or by a link.
    var hasFile: Bool {
        mediaFile != nil || !(Self.cleaned(mediaUrl) ?? "").isEmpty
    }

    var isImage: Bool { kind == .image && hasFile }
    var isAudio: Bool { kind == .audio && hasFile }
    /// A row points at a file, but nothing says what kind it is.
    var isUnknownFile: Bool { kind == .text && hasFile }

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
