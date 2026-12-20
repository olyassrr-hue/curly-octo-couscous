import Foundation

struct SupabaseConfig: Equatable {
    var projectURL: URL
    var anonKey: String
}

/// Talks to Supabase over plain HTTPS.
///
/// Two parts are used:
/// - Auth (`/auth/v1/...`): one anonymous user per phone, so there is no login.
/// - PostgREST (`/rest/v1/...`): rooms, messages and members.
///
/// Live updates come from a short poll in `AppState`, so no WebSocket code is
/// needed and the app has no third-party packages.
actor SupabaseClient {
    private let config: SupabaseConfig
    private let defaults: UserDefaults
    private let urlSession: URLSession

    private var accessToken: String?
    private var refreshToken: String?
    private var userId: String?

    private enum Key {
        static let access = "relay.accessToken"
        static let refresh = "relay.refreshToken"
        static let user = "relay.userId"
    }

    init(config: SupabaseConfig, defaults: UserDefaults = .standard) {
        self.config = config
        self.defaults = defaults
        self.accessToken = defaults.string(forKey: Key.access)
        self.refreshToken = defaults.string(forKey: Key.refresh)
        self.userId = defaults.string(forKey: Key.user)

        let sessionConfig = URLSessionConfiguration.default
        sessionConfig.timeoutIntervalForRequest = 20
        sessionConfig.timeoutIntervalForResource = 30
        sessionConfig.waitsForConnectivity = false
        self.urlSession = URLSession(configuration: sessionConfig)
    }

    // MARK: - Session

    /// Returns the user id of this phone, and makes an anonymous user on the
    /// first run.
    func ensureSession() async throws -> String {
        if let userId, accessToken != nil {
            return userId
        }

        let body = try encode(SignUpBody())
        let data = try await send(
            "POST",
            "/auth/v1/signup",
            authorized: false,
            body: body
        )
        let response: SignUpResponse = try decode(data)

        accessToken = response.accessToken
        refreshToken = response.refreshToken
        userId = response.user.id
        defaults.set(response.accessToken, forKey: Key.access)
        defaults.set(response.refreshToken, forKey: Key.refresh)
        defaults.set(response.user.id, forKey: Key.user)
        return response.user.id
    }

    func signOut() async {
        accessToken = nil
        refreshToken = nil
        userId = nil
        defaults.removeObject(forKey: Key.access)
        defaults.removeObject(forKey: Key.refresh)
        defaults.removeObject(forKey: Key.user)
    }

    /// Saves the name shown next to this person's messages.
    func setDisplayName(_ name: String, userId: String) async throws {
        let row = ProfileRow(id: userId, displayName: name)
        _ = try await send(
            "POST",
            "/rest/v1/profiles",
            extraHeaders: ["Prefer": "resolution=merge-duplicates,return=minimal"],
            body: try encode(row)
        )
    }

    // MARK: - Rooms

    func rooms() async throws -> [RoomSummary] {
        let data = try await send(
            "GET",
            "/rest/v1/my_rooms",
            query: [
                URLQueryItem(name: "select", value: "*"),
                URLQueryItem(name: "order", value: "last_activity.desc"),
            ]
        )
        return try decode(data)
    }

    func createRoom(
        name: String,
        topic: String,
        isPrivate: Bool,
        isSpace: Bool
    ) async throws -> String {
        let params = CreateRoomParams(
            name: name,
            topic: topic.isEmpty ? nil : topic,
            isPrivate: isPrivate,
            isSpace: isSpace
        )
        let data = try await send(
            "POST",
            "/rest/v1/rpc/create_room",
            body: try encode(params)
        )
        return try decode(data)
    }

    func joinRoom(code: String) async throws -> String {
        let params = JoinRoomParams(code: code.lowercased())
        let data = try await send(
            "POST",
            "/rest/v1/rpc/join_room",
            body: try encode(params)
        )
        return try decode(data)
    }

    // MARK: - Messages

    func messages(roomId: String, limit: Int) async throws -> [ChatMessage] {
        let data = try await send(
            "GET",
            "/rest/v1/messages",
            query: [
                URLQueryItem(name: "select", value: "*"),
                URLQueryItem(name: "room_id", value: "eq.\(roomId)"),
                URLQueryItem(name: "order", value: "created_at.desc"),
                URLQueryItem(name: "limit", value: String(limit)),
            ]
        )
        let rows: [ChatMessage] = try decode(data)
        return Array(rows.reversed())
    }

    func sendMessage(
        roomId: String,
        authorId: String,
        authorName: String,
        body: String,
        clientMsgId: String
    ) async throws -> ChatMessage {
        let row = MessageRow(
            roomId: roomId,
            authorId: authorId,
            authorName: authorName,
            body: body,
            clientMsgId: clientMsgId
        )
        let data = try await send(
            "POST",
            "/rest/v1/messages",
            extraHeaders: ["Prefer": "return=representation"],
            body: try encode(row)
        )
        let rows: [ChatMessage] = try decode(data)
        guard let message = rows.first else {
            throw RelayError.message("Supabase did not return the saved message.")
        }
        return message
    }

    func members(roomId: String) async throws -> [MemberSummary] {
        let data = try await send(
            "GET",
            "/rest/v1/room_member_list",
            query: [
                URLQueryItem(name: "select", value: "*"),
                URLQueryItem(name: "room_id", value: "eq.\(roomId)"),
            ]
        )
        let rows: [RoomMemberRow] = try decode(data)
        let me = userId
        return rows.map {
            MemberSummary(userId: $0.userId, displayName: $0.displayName, isOwn: $0.userId == me)
        }
    }

    // MARK: - Transport

    private func send(
        _ method: String,
        _ path: String,
        query: [URLQueryItem] = [],
        authorized: Bool = true,
        extraHeaders: [String: String] = [:],
        body: Data? = nil
    ) async throws -> Data {
        var (status, data) = try await perform(
            method,
            path,
            query: query,
            authorized: authorized,
            extraHeaders: extraHeaders,
            body: body
        )

        if status == 401, authorized, refreshToken != nil {
            try await refreshSession()
            (status, data) = try await perform(
                method,
                path,
                query: query,
                authorized: authorized,
                extraHeaders: extraHeaders,
                body: body
            )
        }

        guard (200..<300).contains(status) else {
            throw RelayError.message(Self.serverMessage(data, status: status))
        }
        return data
    }

    private func perform(
        _ method: String,
        _ path: String,
        query: [URLQueryItem],
        authorized: Bool,
        extraHeaders: [String: String],
        body: Data?
    ) async throws -> (Int, Data) {
        var components = URLComponents(
            url: config.projectURL,
            resolvingAgainstBaseURL: false
        )
        components?.path = path.hasPrefix("/") ? path : "/" + path
        if !query.isEmpty {
            components?.queryItems = query
        }
        guard let url = components?.url else {
            throw RelayError.message("That project URL is not valid.")
        }

        var request = URLRequest(url: url)
        request.httpMethod = method
        request.setValue(config.anonKey, forHTTPHeaderField: "apikey")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if let body {
            request.httpBody = body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if authorized, let accessToken {
            request.setValue("Bearer \(accessToken)", forHTTPHeaderField: "Authorization")
        }
        for (name, value) in extraHeaders {
            request.setValue(value, forHTTPHeaderField: name)
        }

        do {
            let (data, response) = try await urlSession.data(for: request)
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            return (status, data)
        } catch {
            throw RelayError.message(
                "No connection to Supabase. Check your internet and try again."
            )
        }
    }

    private func refreshSession() async throws {
        guard let refreshToken else { return }

        let body = try encode(RefreshBody(refreshToken: refreshToken))
        let (status, data) = try await perform(
            "POST",
            "/auth/v1/token",
            query: [URLQueryItem(name: "grant_type", value: "refresh_token")],
            authorized: false,
            extraHeaders: [:],
            body: body
        )
        guard (200..<300).contains(status) else {
            throw RelayError.message(Self.serverMessage(data, status: status))
        }

        let response: RefreshResponse = try decode(data)
        accessToken = response.accessToken
        self.refreshToken = response.refreshToken
        defaults.set(response.accessToken, forKey: Key.access)
        defaults.set(response.refreshToken, forKey: Key.refresh)
    }

    private func encode<T: Encodable>(_ value: T) throws -> Data {
        try JSONEncoder().encode(value)
    }

    private func decode<T: Decodable>(_ data: Data) throws -> T {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        do {
            return try decoder.decode(T.self, from: data)
        } catch {
            throw RelayError.message(
                "Unexpected answer from Supabase. Check the database script. (\(error.localizedDescription))"
            )
        }
    }

    private static func serverMessage(_ data: Data, status: Int) -> String {
        struct ErrorBody: Decodable {
            let message: String?
            let error: String?
            let errorDescription: String?
            let hint: String?
        }
        if let body = try? JSONDecoder().decode(ErrorBody.self, from: data) {
            for text in [body.message, body.errorDescription, body.error, body.hint] {
                if let text, !text.isEmpty { return text }
            }
        }
        let text = String(data: data, encoding: .utf8) ?? ""
        if !text.isEmpty { return text }
        return status == 401
            ? "Supabase rejected the key. Copy the anon public key again."
            : "Supabase answered with error \(status)."
    }
}

// MARK: - Wire shapes

private struct SignUpBody: Encodable {
    let data: [String: String] = [:]
}

private struct SignUpResponse: Decodable {
    let accessToken: String
    let refreshToken: String
    let user: AuthUser

    enum CodingKeys: String, CodingKey {
        case accessToken = "access_token"
        case refreshToken = "refresh_token"
        case user
    }
}

private struct AuthUser: Decodable {
    let id: String
}

private struct RefreshBody: Encodable {
    let refreshToken: String

    enum CodingKeys: String, CodingKey {
        case refreshToken = "refresh_token"
    }
}

private struct RefreshResponse: Decodable {
    let accessToken: String
    let refreshToken: String

    enum CodingKeys: String, CodingKey {
        case accessToken = "access_token"
        case refreshToken = "refresh_token"
    }
}

private struct ProfileRow: Encodable {
    let id: String
    let displayName: String

    enum CodingKeys: String, CodingKey {
        case id
        case displayName = "display_name"
    }
}

private struct CreateRoomParams: Encodable {
    let name: String
    let topic: String?
    let isPrivate: Bool
    let isSpace: Bool

    enum CodingKeys: String, CodingKey {
        case name = "p_name"
        case topic = "p_topic"
        case isPrivate = "p_is_private"
        case isSpace = "p_is_space"
    }
}

private struct JoinRoomParams: Encodable {
    let code: String

    enum CodingKeys: String, CodingKey {
        case code = "p_code"
    }
}

private struct MessageRow: Encodable {
    let roomId: String
    let authorId: String
    let authorName: String
    let body: String
    let clientMsgId: String

    enum CodingKeys: String, CodingKey {
        case roomId = "room_id"
        case authorId = "author_id"
        case authorName = "author_name"
        case body
        case clientMsgId = "client_msg_id"
    }
}
