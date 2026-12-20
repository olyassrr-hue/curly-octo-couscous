import Foundation
import SwiftUI

/// The single source of truth for the SwiftUI screens.
///
/// All engine work goes through `RelayCoreBridge`; the state is updated from
/// core events and from the return values of core methods.
@MainActor
final class AppState: ObservableObject {
    @Published private(set) var session: SessionInfo?
    @Published private(set) var rooms: [RoomSummary] = []
    @Published private(set) var messages: [String: [ChatMessage]] = [:]
    @Published private(set) var members: [String: [MemberSummary]] = [:]
    @Published private(set) var syncPhase: SyncPhase = .offline
    @Published var activeRoomId: String?
    @Published private(set) var call: CallState?
    @Published private(set) var lastSignal: CallSignal?
    @Published var errorMessage: String?
    @Published private(set) var startupError: String?
    @Published private(set) var isWorking = false

    private var bridge: RelayCoreBridge?
    private var started = false

    init() {
        do {
            let bridge = try RelayCoreBridge(dataDirectory: Self.dataDirectory())
            self.bridge = bridge
            bridge.onEvent = { [weak self] event in
                Task { @MainActor in
                    self?.handle(event: event)
                }
            }
        } catch {
            startupError = error.localizedDescription
        }
    }

    // MARK: - Lifecycle

    func start() async {
        guard !started else { return }
        started = true
        guard startupError == nil else { return }

        do {
            let boot: BootstrapResponse = try await request("bootstrap")
            rooms = Self.sorted(boot.rooms)
            session = boot.session
            if boot.authenticated {
                try? await fire("connect")
                await refreshRooms()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func signIn(serverUrl: String, token: String, displayName: String) async {
        isWorking = true
        defer { isWorking = false }
        do {
            var args: [String: Any] = ["serverUrl": serverUrl, "token": token]
            let trimmedName = displayName.trimmingCharacters(in: .whitespaces)
            if !trimmedName.isEmpty { args["displayName"] = trimmedName }

            let info: SessionInfo = try await request("signIn", args)
            session = info
            errorMessage = nil
            await refreshRooms()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func signOut() async {
        do {
            try await fire("signOut")
            session = nil
            rooms = []
            messages = [:]
            members = [:]
            call = nil
            activeRoomId = nil
            syncPhase = .offline
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Rooms

    func refreshRooms() async {
        do {
            let list: [RoomSummary] = try await request("refreshRooms")
            rooms = Self.sorted(list)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    @discardableResult
    func createRoom(name: String, topic: String, isPublic: Bool, inviteCode: String) async throws -> RoomSummary {
        var args: [String: Any] = [
            "name": name,
            "visibility": isPublic ? "public" : "private",
            "isSpace": false,
            "isDirect": false,
        ]
        if !topic.trimmingCharacters(in: .whitespaces).isEmpty { args["topic"] = topic }
        if !inviteCode.trimmingCharacters(in: .whitespaces).isEmpty { args["inviteCode"] = inviteCode }

        let room: RoomSummary = try await request("createRoom", args)
        if !rooms.contains(where: { $0.id == room.id }) {
            rooms = Self.sorted(rooms + [room])
        }
        return room
    }

    func joinRoom(code: String) async throws {
        let room: RoomSummary = try await request("joinRoom", ["code": code])
        if !rooms.contains(where: { $0.id == room.id }) {
            rooms = Self.sorted(rooms + [room])
        }
        activeRoomId = room.id
    }

    func open(roomId: String) async {
        activeRoomId = roomId
        do {
            let view: RoomView = try await request("openRoom", ["roomId": roomId])
            messages[roomId] = view.messages
            members[roomId] = view.members
            if view.call != nil && view.call?.roomId == roomId {
                call = view.call
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func loadOlder(roomId: String) async {
        do {
            _ = try await request("loadOlder", ["roomId": roomId]) as Bool
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Messages

    /// Sends a message. The core writes the local echo first, so the bubble
    /// appears with `sending` before this call returns.
    func send(text: String, in roomId: String) async {
        let body = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else { return }
        do {
            let message: ChatMessage = try await request(
                "sendMessage",
                ["roomId": roomId, "body": body]
            )
            merge(message, into: roomId)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func retry(_ message: ChatMessage) async {
        do {
            let updated: ChatMessage = try await request(
                "retryMessage",
                ["roomId": message.roomId, "clientMsgId": message.clientMsgId]
            )
            merge(updated, into: message.roomId)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func typing(in roomId: String, isTyping: Bool) async {
        try? await fire("sendTyping", ["roomId": roomId, "typing": isTyping])
    }

    // MARK: - Calls

    func startCall(in roomId: String, video: Bool) async {
        do {
            let state: CallState = try await request(
                "startCall",
                ["roomId": roomId, "video": video]
            )
            call = state
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func callAction(_ action: String) async {
        guard let call else { return }
        do {
            let updated: CallState? = try await request(
                "callAction",
                ["callId": call.callId, "action": action]
            )
            self.call = updated
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func toggleMute() async {
        guard let call else { return }
        await callAction(call.isMuted ? "unmute" : "mute")
    }

    // MARK: - Core events

    private func handle(event: [String: Any]) {
        guard let type = event["type"] as? String else { return }

        switch type {
        case "roomsUpdated":
            if let list: [RoomSummary] = decode(event["rooms"]) {
                rooms = Self.sorted(list)
            }
        case "timelineUpdated":
            guard let roomId = event["roomId"] as? String,
                  let list: [ChatMessage] = decode(event["messages"]) else { return }
            messages[roomId] = list
        case "membersUpdated":
            guard let roomId = event["roomId"] as? String,
                  let list: [MemberSummary] = decode(event["members"]) else { return }
            members[roomId] = list
        case "syncState":
            if let raw = event["state"] as? String, let phase = SyncPhase(rawValue: raw) {
                syncPhase = phase
            }
        case "sessionChanged":
            session = decode(event["session"])
        case "callUpdated":
            call = decode(event["call"])
        case "callSignalReceived":
            lastSignal = decode(event["signal"])
        case "error":
            errorMessage = event["message"] as? String
        default:
            break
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

    private func merge(_ message: ChatMessage, into roomId: String) {
        var list = messages[roomId] ?? []
        if let index = list.firstIndex(where: { $0.clientMsgId == message.clientMsgId }) {
            list[index] = message
        } else {
            list.append(message)
        }
        list.sort { $0.timestampMs < $1.timestampMs }
        messages[roomId] = list
    }

    private func request<T: Decodable>(_ method: String, _ args: [String: Any] = [:]) async throws -> T {
        guard let bridge else { throw RelayError.message(startupError ?? "The core is not open.") }
        return try await bridge.request(method, args)
    }

    private func fire(_ method: String, _ args: [String: Any] = [:]) async throws {
        guard let bridge else { throw RelayError.message(startupError ?? "The core is not open.") }
        try await bridge.fire(method, args)
    }

    private func decode<T: Decodable>(_ value: Any?) -> T? {
        guard let value, JSONSerialization.isValidJSONObject(value) else { return nil }
        guard let data = try? JSONSerialization.data(withJSONObject: value) else { return nil }
        return try? JSONDecoder().decode(T.self, from: data)
    }

    private static func sorted(_ rooms: [RoomSummary]) -> [RoomSummary] {
        rooms.sorted { lhs, rhs in
            if lhs.isSpace != rhs.isSpace { return lhs.isSpace && !rhs.isSpace }
            let left = lhs.lastActivityTs ?? lhs.createdAtMs
            let right = rhs.lastActivityTs ?? rhs.createdAtMs
            if left != right { return left > right }
            return lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
        }
    }

    private static func dataDirectory() throws -> URL {
        let base = try FileManager.default.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )
        return base.appendingPathComponent("Relay", isDirectory: true)
    }
}
