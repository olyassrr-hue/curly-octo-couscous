import Foundation

// Swift mirrors of the JSON snapshots from `relay-core` (serde camelCase).

struct SessionInfo: Codable, Equatable, Identifiable {
    let userId: String
    let displayName: String
    let serverUrl: String
    let deviceId: String

    var id: String { userId }
    var initials: String { String(displayName.prefix(2)).uppercased() }
}

struct BootstrapResponse: Codable {
    let configured: Bool
    let authenticated: Bool
    let session: SessionInfo?
    let rooms: [RoomSummary]
}

struct RoomSummary: Codable, Identifiable, Equatable {
    let id: String
    let name: String
    let topic: String?
    let visibility: String
    let joinCode: String?
    let isSpace: Bool
    let isDirect: Bool
    let unread: UInt64
    let members: UInt64
    let lastMessage: String?
    let lastActivityTs: UInt64?
    let createdAtMs: UInt64
}

struct MemberSummary: Codable, Identifiable, Equatable {
    let userId: String
    let displayName: String
    let isOwn: Bool
    let isOnline: Bool

    var id: String { userId }
    var initials: String { String(displayName.prefix(2)).uppercased() }
}

struct ReplyPreview: Codable, Equatable {
    let messageId: String
    let senderName: String
    let body: String
}

struct Attachment: Codable, Equatable {
    let kind: String
    let filename: String
    let mime: String?
    let size: UInt64?
    let url: String?
}

enum SendState: String, Codable {
    case sending
    case sent
    case failed
}

struct ChatMessage: Codable, Identifiable, Equatable {
    let id: String
    let clientMsgId: String
    let serverId: String?
    let roomId: String
    let senderId: String
    let senderName: String
    let body: String
    let isOwn: Bool
    let isEdited: Bool
    let isDeleted: Bool
    let timestampMs: UInt64
    let sendState: SendState
    let replyTo: ReplyPreview?
    let attachment: Attachment?

    var date: Date { Date(timeIntervalSince1970: Double(timestampMs) / 1000) }
}

struct RoomView: Codable {
    let roomId: String
    let messages: [ChatMessage]
    let members: [MemberSummary]
    let call: CallState?
    let hasMore: Bool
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

struct CallState: Codable, Identifiable, Equatable {
    let callId: String
    let roomId: String
    let roomName: String
    let peerId: String
    let peerName: String
    let direction: String
    let phase: String
    let isVideo: Bool
    let isMuted: Bool
    let startedAtMs: UInt64

    var id: String { callId }
    var isIncoming: Bool { direction == "incoming" }
    var isRinging: Bool { phase == "ringing" }
    var isActive: Bool { phase == "active" }
}

struct CallSignal: Codable, Equatable {
    let callId: String
    let roomId: String
    let kind: String
    let payload: String?
}

enum RelayError: LocalizedError {
    case message(String)

    var errorDescription: String? {
        switch self {
        case .message(let text): return text
        }
    }
}
