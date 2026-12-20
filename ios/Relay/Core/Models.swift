import Foundation

/// The signed-in person on this phone.
struct SessionInfo: Equatable, Identifiable {
    let userId: String
    let displayName: String

    var id: String { userId }
    var initials: String { String(displayName.prefix(2)).uppercased() }
}

/// One row of the `my_rooms` view in Supabase.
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

    enum CodingKeys: String, CodingKey {
        case id, name, topic
        case isPrivate, isSpace, inviteCode, memberCount, lastMessage, lastActivity
    }

    var activityDate: Date { RelayDate.parse(lastActivity) ?? .distantPast }
}

/// One row of the `room_member_list` view.
struct RoomMemberRow: Codable, Equatable {
    let roomId: String
    let userId: String
    let displayName: String
}

struct MemberSummary: Identifiable, Equatable {
    let userId: String
    let displayName: String
    var isOwn: Bool = false

    var id: String { userId }
    var initials: String { String(displayName.prefix(2)).uppercased() }
}

enum SendState {
    case sending
    case sent
    case failed
}

/// One row of the `messages` table. `sendState` stays on the phone only.
struct ChatMessage: Codable, Identifiable, Equatable {
    let id: String
    let clientMsgId: String
    let roomId: String
    let authorId: String
    let authorName: String
    let body: String
    let createdAt: String
    var sendState: SendState = .sent

    enum CodingKeys: String, CodingKey {
        case id, clientMsgId, roomId, authorId, authorName, body, createdAt
    }

    var date: Date { RelayDate.parse(createdAt) ?? .distantPast }
}

enum SyncPhase: String {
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

    static func string(from date: Date) -> String {
        withFraction.string(from: date)
    }
}
