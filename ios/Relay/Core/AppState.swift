import Foundation
import SwiftUI

/// The single source of truth for the SwiftUI screens.
///
/// All network work goes through `SupabaseClient`. Rooms and messages come back
/// from Supabase; the open room refreshes with a short poll so new messages
/// appear without extra libraries.
@MainActor
final class AppState: ObservableObject {
    @Published private(set) var isConfigured: Bool
    @Published private(set) var session: SessionInfo?
    @Published private(set) var rooms: [RoomSummary] = []
    @Published private(set) var messages: [String: [ChatMessage]] = [:]
    @Published private(set) var members: [String: [MemberSummary]] = [:]
    @Published private(set) var syncPhase: SyncPhase = .offline
    @Published var activeRoomId: String?
    @Published var errorMessage: String?
    @Published private(set) var isWorking = false

    private var client: SupabaseClient?
    private var pollTask: Task<Void, Never>?

    private enum Storage {
        static let projectURL = "relay.projectURL"
        static let anonKey = "relay.anonKey"
        static let displayName = "relay.displayName"
    }

    init() {
        isConfigured = Self.loadConfig() != nil
    }

    // MARK: - Setup

    var savedProjectURL: String {
        UserDefaults.standard.string(forKey: Storage.projectURL) ?? ""
    }

    var savedAnonKey: String {
        UserDefaults.standard.string(forKey: Storage.anonKey) ?? ""
    }

    var savedDisplayName: String {
        UserDefaults.standard.string(forKey: Storage.displayName) ?? ""
    }

    /// First run, and the Connect screen: store the project settings, make an
    /// anonymous user and save the name.
    func connect(projectURL: String, anonKey: String, displayName: String) async {
        guard !isWorking else { return }
        isWorking = true
        defer { isWorking = false }

        do {
            let url = try Self.parseProjectURL(projectURL)
            let key = anonKey.trimmingCharacters(in: .whitespacesAndNewlines)
            guard key.count > 20 else {
                throw RelayError.message("That key is too short. Copy the anon public key again.")
            }
            let name = displayName.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !name.isEmpty else {
                throw RelayError.message("Type a name first.")
            }

            let client = SupabaseClient(config: SupabaseConfig(projectURL: url, anonKey: key))
            let userId = try await client.ensureSession()
            try await client.setDisplayName(name, userId: userId)

            UserDefaults.standard.set(url.absoluteString, forKey: Storage.projectURL)
            UserDefaults.standard.set(key, forKey: Storage.anonKey)
            UserDefaults.standard.set(name, forKey: Storage.displayName)

            self.client = client
            self.session = SessionInfo(userId: userId, displayName: name)
            self.isConfigured = true
            self.syncPhase = .connected
            self.errorMessage = nil
            await refreshRooms()
        } catch {
            syncPhase = .error
            errorMessage = error.localizedDescription
        }
    }

    /// Called once by the root view. Reuses the saved session when there is one.
    func start() async {
        guard client == nil, session == nil else { return }
        guard let config = Self.loadConfig() else { return }

        isWorking = true
        defer { isWorking = false }
        syncPhase = .connecting

        do {
            let client = SupabaseClient(config: config)
            let userId = try await client.ensureSession()
            let name = savedDisplayName.isEmpty ? "Me" : savedDisplayName
            try? await client.setDisplayName(name, userId: userId)

            self.client = client
            self.session = SessionInfo(userId: userId, displayName: name)
            self.isConfigured = true
            self.syncPhase = .connected
            await refreshRooms()
        } catch {
            syncPhase = .error
            errorMessage = error.localizedDescription
        }
    }

    func signOut() async {
        pollTask?.cancel()
        pollTask = nil
        await client?.signOut()
        client = nil
        session = nil
        rooms = []
        messages = [:]
        members = [:]
        activeRoomId = nil
        syncPhase = .offline
    }

    // MARK: - Rooms

    func refreshRooms() async {
        guard let client else { return }
        do {
            let list = try await client.rooms()
            rooms = list.sorted { $0.activityDate > $1.activityDate }
            if syncPhase != .connected { syncPhase = .connected }
        } catch {
            syncPhase = .error
            errorMessage = error.localizedDescription
        }
    }

    @discardableResult
    func createRoom(
        name: String,
        topic: String,
        isPrivate: Bool,
        isSpace: Bool
    ) async throws -> RoomSummary {
        guard let client else { throw RelayError.message("Connect first.") }
        let roomId = try await client.createRoom(
            name: name,
            topic: topic,
            isPrivate: isPrivate,
            isSpace: isSpace
        )
        await refreshRooms()
        guard let room = rooms.first(where: { $0.id == roomId }) else {
            throw RelayError.message("Room made. Pull to refresh the list.")
        }
        return room
    }

    func joinRoom(code: String) async throws {
        guard let client else { throw RelayError.message("Connect first.") }
        let roomId = try await client.joinRoom(code: code)
        await refreshRooms()
        activeRoomId = roomId
    }

    // MARK: - Open room

    func open(roomId: String) async {
        activeRoomId = roomId
        pollTask?.cancel()
        await load(roomId: roomId)
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 2_500_000_000)
                if Task.isCancelled { return }
                await self?.load(roomId: roomId)
            }
        }
    }

    func closeRoom() {
        pollTask?.cancel()
        pollTask = nil
    }

    private func load(roomId: String) async {
        guard let client else { return }
        do {
            async let messageTask = client.messages(roomId: roomId, limit: 80)
            async let memberTask = client.members(roomId: roomId)

            let fetchedMessages = try await messageTask
            let fetchedMembers = try await memberTask

            messages[roomId] = Self.merge(local: messages[roomId] ?? [], server: fetchedMessages)
            members[roomId] = fetchedMembers
            if syncPhase != .connected { syncPhase = .connected }
        } catch {
            syncPhase = .error
        }
    }

    // MARK: - Messages

    func send(text: String, in roomId: String) async {
        guard let client, let session else { return }
        let body = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else { return }

        let clientMsgId = UUID().uuidString
        let local = ChatMessage(
            id: "local:\(clientMsgId)",
            clientMsgId: clientMsgId,
            roomId: roomId,
            authorId: session.userId,
            authorName: session.displayName,
            body: body,
            createdAt: RelayDate.string(from: Date()),
            sendState: .sending
        )
        replace(local, in: roomId)

        do {
            let saved = try await client.sendMessage(
                roomId: roomId,
                authorId: session.userId,
                authorName: session.displayName,
                body: body,
                clientMsgId: clientMsgId
            )
            replace(saved, in: roomId)
        } catch {
            updateState(.failed, clientMsgId: clientMsgId, roomId: roomId)
            errorMessage = error.localizedDescription
        }
    }

    func retry(_ message: ChatMessage) async {
        guard let client, let session else { return }
        updateState(.sending, clientMsgId: message.clientMsgId, roomId: message.roomId)
        do {
            let saved = try await client.sendMessage(
                roomId: message.roomId,
                authorId: session.userId,
                authorName: session.displayName,
                body: message.body,
                clientMsgId: message.clientMsgId
            )
            replace(saved, in: message.roomId)
        } catch {
            updateState(.failed, clientMsgId: message.clientMsgId, roomId: message.roomId)
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Helpers

    func room(id: String?) -> RoomSummary? {
        guard let id else { return nil }
        return rooms.first(where: { $0.id == id })
    }

    func roomMembers(_ roomId: String) -> [MemberSummary] {
        members[roomId] ?? []
    }

    func isOwn(_ message: ChatMessage) -> Bool {
        message.authorId == session?.userId
    }

    private func replace(_ message: ChatMessage, in roomId: String) {
        var list = messages[roomId] ?? []
        if let index = list.firstIndex(where: { $0.clientMsgId == message.clientMsgId }) {
            list[index] = message
        } else {
            list.append(message)
        }
        list.sort { $0.date < $1.date }
        messages[roomId] = list
    }

    private func updateState(_ state: SendState, clientMsgId: String, roomId: String) {
        guard var list = messages[roomId],
              let index = list.firstIndex(where: { $0.clientMsgId == clientMsgId }) else {
            return
        }
        list[index].sendState = state
        messages[roomId] = list
    }

    /// Server rows win. Local rows that are still sending or failed stay, so a
    /// bubble never vanishes while the phone waits for the round trip.
    private static func merge(local: [ChatMessage], server: [ChatMessage]) -> [ChatMessage] {
        let serverIds = Set(server.map(\.clientMsgId))
        var result = server
        for message in local where !serverIds.contains(message.clientMsgId) && message.sendState != .sent {
            result.append(message)
        }
        result.sort { $0.date < $1.date }
        return result
    }

    private static func parseProjectURL(_ text: String) throws -> URL {
        var cleaned = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if !cleaned.lowercased().hasPrefix("http") {
            cleaned = "https://" + cleaned
        }
        guard let url = URL(string: cleaned), let host = url.host, host.contains(".") else {
            throw RelayError.message("That project URL is not valid. It looks like https://abcd.supabase.co")
        }
        return url
    }

    private static func loadConfig() -> SupabaseConfig? {
        guard
            let urlText = UserDefaults.standard.string(forKey: Storage.projectURL),
            let url = URL(string: urlText),
            let key = UserDefaults.standard.string(forKey: Storage.anonKey),
            !key.isEmpty
        else {
            return nil
        }
        return SupabaseConfig(projectURL: url, anonKey: key)
    }
}
