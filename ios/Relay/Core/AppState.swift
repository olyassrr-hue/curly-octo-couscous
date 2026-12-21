import Foundation
import SwiftUI

/// The single source of truth for the SwiftUI screens.
///
/// All work goes through `RelayCoreBridge`, which owns the Rust engine. The
/// engine talks to Supabase; this type only holds what the screens draw.
@MainActor
final class AppState: ObservableObject {
    @Published private(set) var isConfigured = false
    @Published private(set) var session: SessionInfo?
    @Published private(set) var rooms: [RoomSummary] = []
    @Published private(set) var messages: [String: [ChatMessage]] = [:]
    @Published private(set) var members: [String: [MemberSummary]] = [:]
    @Published private(set) var syncPhase: SyncPhase = .offline
    @Published var activeRoomId: String?
    @Published var errorMessage: String?
    @Published private(set) var isWorking = false
    @Published private(set) var isUploadingFile = false

    private var bridge: RelayCoreBridge?
    private var started = false
    private var pollTask: Task<Void, Never>?

    private enum Storage {
        static let projectURL = "relay.projectURL"
        static let anonKey = "relay.anonKey"
        static let email = "relay.email"
    }

    /// The one project this build talks to. Both values are public: row level
    /// security in the database decides what a person can read.
    private enum Defaults {
        static let projectURL = "https://ivdibqyywabamypkhgox.supabase.co"
        static let publishableKey = "sb_publishable_LOVGjpwj2xq9RM0bq9atWQ_NQ80m3AH"
    }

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
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Setup

    var savedProjectURL: String {
        let saved = UserDefaults.standard.string(forKey: Storage.projectURL) ?? ""
        return saved.isEmpty ? Defaults.projectURL : saved
    }

    var savedAnonKey: String {
        let saved = UserDefaults.standard.string(forKey: Storage.anonKey) ?? ""
        return saved.isEmpty ? Defaults.publishableKey : saved
    }

    var savedEmail: String {
        UserDefaults.standard.string(forKey: Storage.email) ?? ""
    }

    /// First run: store the Supabase project, then sign in with the email
    /// address and the password. An address the project has not seen yet makes
    /// the account, after the person opens the link Supabase mails.
    func connect(
        projectURL: String,
        anonKey: String,
        email: String,
        password: String
    ) async {
        guard !isWorking, let bridge else { return }
        isWorking = true
        defer { isWorking = false }

        do {
            let url = projectURL.trimmingCharacters(in: .whitespacesAndNewlines)
            let key = anonKey.trimmingCharacters(in: .whitespacesAndNewlines)
            let address = email.trimmingCharacters(in: .whitespacesAndNewlines)
            let secret = password.trimmingCharacters(in: .whitespacesAndNewlines)

            let info: SessionInfo = try await bridge.request("signIn", [
                "projectUrl": url,
                "anonKey": key,
                "email": address,
                "password": secret,
            ])

            UserDefaults.standard.set(url, forKey: Storage.projectURL)
            UserDefaults.standard.set(key, forKey: Storage.anonKey)
            UserDefaults.standard.set(address, forKey: Storage.email)

            session = info
            isConfigured = true
            syncPhase = .connected
            errorMessage = nil
            await refreshRooms()
        } catch {
            syncPhase = .error
            errorMessage = error.localizedDescription
        }
    }

    /// Sign in with Apple. The core sends the identity token and the nonce to
    /// Supabase, which makes the account the first time.
    func connectWithApple(
        projectURL: String,
        anonKey: String,
        idToken: String,
        nonce: String,
        displayName: String
    ) async {
        guard !isWorking, let bridge else { return }
        isWorking = true
        defer { isWorking = false }

        do {
            let url = projectURL.trimmingCharacters(in: .whitespacesAndNewlines)
            let key = anonKey.trimmingCharacters(in: .whitespacesAndNewlines)
            let info: SessionInfo = try await bridge.request("signInWithApple", [
                "projectUrl": url,
                "anonKey": key,
                "idToken": idToken,
                "nonce": nonce,
                "displayName": displayName,
            ])

            UserDefaults.standard.set(url, forKey: Storage.projectURL)
            UserDefaults.standard.set(key, forKey: Storage.anonKey)

            session = info
            isConfigured = true
            syncPhase = .connected
            errorMessage = nil
            await refreshRooms()
        } catch {
            syncPhase = .error
            errorMessage = error.localizedDescription
        }
    }

    /// Called once by the root view. Reuses the saved session when there is one.
    func start() async {
        guard !started, let bridge else { return }
        started = true

        do {
            let boot: BootstrapResponse = try await bridge.request("bootstrap")
            rooms = Self.sorted(boot.rooms)
            session = boot.session
            isConfigured = boot.configured
            if boot.authenticated {
                await refreshRooms()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func signOut() async {
        pollTask?.cancel()
        pollTask = nil
        do {
            try await bridge?.fire("signOut")
            session = nil
            rooms = []
            messages = [:]
            members = [:]
            activeRoomId = nil
            syncPhase = .offline
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Rooms

    func refreshRooms() async {
        guard let bridge else { return }
        do {
            let list: [RoomSummary] = try await bridge.request("refreshRooms")
            rooms = Self.sorted(list)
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
        guard let bridge else { throw RelayError.message("The core is not open.") }
        let room: RoomSummary = try await bridge.request("createRoom", [
            "name": name,
            "topic": topic,
            "isPrivate": isPrivate,
            "isSpace": isSpace,
        ])
        if !rooms.contains(where: { $0.id == room.id }) {
            rooms = Self.sorted(rooms + [room])
        }
        return room
    }

    func joinRoom(code: String) async throws {
        guard let bridge else { throw RelayError.message("The core is not open.") }
        let room: RoomSummary = try await bridge.request("joinRoom", ["code": code])
        if !rooms.contains(where: { $0.id == room.id }) {
            rooms = Self.sorted(rooms + [room])
        }
        activeRoomId = room.id
    }

    // MARK: - Open room

    func open(roomId: String) async {
        activeRoomId = roomId
        pollTask?.cancel()
        await load(roomId: roomId)
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 3_000_000_000)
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
        guard let bridge else { return }
        do {
            let view: RoomView = try await bridge.request("openRoom", ["roomId": roomId])
            messages[roomId] = Self.merge(local: messages[roomId] ?? [], server: view.messages)
            members[roomId] = view.members
            if syncPhase != .connected { syncPhase = .connected }
            print("relay: room \(roomId) has \(view.messages.count) messages")
        } catch {
            // Keep what the room already shows and say why it failed.
            print("relay: could not load room \(roomId): \(error.localizedDescription)")
            syncPhase = .error
        }
    }

    // MARK: - Messages

    /// The core writes the local echo first, so the bubble shows before the
    /// round trip ends. A failure leaves the bubble with a Retry button.
    func send(text: String, in roomId: String) async {
        guard let bridge else { return }
        let body = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else { return }
        do {
            let message: ChatMessage = try await bridge.request(
                "sendMessage",
                ["roomId": roomId, "body": body]
            )
            merge(message, into: roomId)
        } catch {
            // The failed row arrives as a timeline event and shows Retry.
        }
    }

    func retry(_ message: ChatMessage) async {
        guard let bridge else { return }
        do {
            let updated: ChatMessage = try await bridge.request(
                "retryMessage",
                ["roomId": message.roomId, "clientMsgId": message.clientMsgId]
            )
            merge(updated, into: message.roomId)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Pictures and voice notes

    /// Short-lived links to stored files, kept until shortly before they die.
    private var signedLinks: [String: (url: URL, expires: Date)] = [:]

    func mediaURL(_ path: String) async -> URL? {
        if let hit = signedLinks[path], hit.expires > Date() {
            return hit.url
        }
        guard let bridge else { return nil }
        do {
            let text: String = try await bridge.request("mediaUrl", ["mediaPath": path])
            guard let url = Self.absoluteLink(text, projectURL: savedProjectURL) else {
                return nil
            }
            signedLinks[path] = (url, Date().addingTimeInterval(3000))
            return url
        } catch {
            return nil
        }
    }

    /// The first link for one message, or nil when the row has no file.
    func mediaURL(for message: ChatMessage) async -> URL? {
        await mediaLinks(for: message).first
    }

    /// Every way to one file, best first: the link on the row, a new
    /// short-lived link, the public object link, then the signed-in link.
    /// The views try each in turn, so a private bucket and a public bucket
    /// both work, and a stale link is not the end.
    func mediaLinks(for message: ChatMessage) async -> [URL] {
        var links: [URL] = []
        if let direct = Self.absoluteLink(message.mediaUrl, projectURL: savedProjectURL) {
            links.append(direct)
        }
        if let path = message.mediaFile {
            if let signed = await mediaURL(path), !links.contains(signed) {
                links.append(signed)
            }
            if let open = Self.storageLink(
                projectURL: savedProjectURL,
                path: path,
                access: "public"
            ), !links.contains(open) {
                links.append(open)
            }
            if let guarded = Self.storageLink(
                projectURL: savedProjectURL,
                path: path,
                access: "authenticated"
            ), !links.contains(guarded) {
                links.append(guarded)
            }
        }
        if links.isEmpty {
            print("relay: message \(message.id) has no file link")
        }
        return links
    }

    /// Reads a link the row or the core sent. A relative path gets the project
    /// address in front of it. Nothing here force-unwraps.
    private static func absoluteLink(_ text: String?, projectURL: String) -> URL? {
        guard let text else { return nil }
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if trimmed.hasPrefix("http://") || trimmed.hasPrefix("https://") {
            return URL(string: trimmed)
        }
        guard trimmed.hasPrefix("/") else { return nil }
        return URL(string: projectURL.trimmingCharacters(in: .whitespacesAndNewlines) + trimmed)
    }

    /// Last try: the object path inside the private bucket, with each part of
    /// the path escaped. The phone may still be refused, and then the row shows
    /// a retry card instead of ending the app.
    private static func storageLink(
        projectURL: String,
        path: String,
        access: String
    ) -> URL? {
        let base = projectURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !base.isEmpty else { return nil }
        let clean = path.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return nil }
        if clean.hasPrefix("http://") || clean.hasPrefix("https://") {
            return URL(string: clean)
        }
        let escaped = clean
            .trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            .split(separator: "/", omittingEmptySubsequences: true)
            .map { part -> String in
                let text = String(part)
                return text.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? text
            }
            .joined(separator: "/")
        guard !escaped.isEmpty else { return nil }
        return URL(string: "\(base)/storage/v1/object/\(access)/chat-media/\(escaped)")
    }

    /// Writes the picture to a temporary file, lets the core upload it and
    /// post the message, then removes the file.
    func sendPhoto(_ data: Data, in roomId: String) async {
        guard let bridge else { return }
        guard !data.isEmpty else {
            errorMessage = "The picture has no data."
            return
        }
        isUploadingFile = true
        defer { isUploadingFile = false }
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("relay-\(UUID().uuidString).jpg")
        let wrote = (try? data.write(to: url, options: .atomic)) != nil
        guard wrote else {
            errorMessage = "The picture could not be saved on this phone."
            return
        }
        defer { try? FileManager.default.removeItem(at: url) }
        do {
            // The engine puts the file in the private bucket and posts the row.
            // Its error text names what failed, so it reaches the alert as is.
            let message: ChatMessage = try await bridge.request("sendMedia", [
                "roomId": roomId,
                "kind": MediaKind.image.rawValue,
                "filePath": url.path,
                "contentType": "image/jpeg",
                "mediaName": url.lastPathComponent,
            ])
            merge(message, into: roomId)
        } catch {
            errorMessage = "Could not send the picture. \(error.localizedDescription)"
        }
    }

    func sendVoiceNote(_ fileURL: URL, durationMs: Int, in roomId: String) async {
        guard let bridge else { return }
        isUploadingFile = true
        defer { isUploadingFile = false }
        do {
            let message: ChatMessage = try await bridge.request("sendMedia", [
                "roomId": roomId,
                "kind": MediaKind.audio.rawValue,
                "filePath": fileURL.path,
                "contentType": "audio/mp4",
                "durationMs": durationMs,
                "mediaName": fileURL.lastPathComponent,
            ])
            merge(message, into: roomId)
        } catch {
            errorMessage = "Could not send the voice note. \(error.localizedDescription)"
        }
        try? FileManager.default.removeItem(at: fileURL)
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
            guard let roomId = event["roomId"] as? String else { return }
            guard let list: [ChatMessage] = decode(event["messages"]) else {
                print("relay: could not read the timeline for room \(roomId)")
                return
            }
            messages[roomId] = list
        case "membersUpdated":
            guard
                let roomId = event["roomId"] as? String,
                let list: [MemberSummary] = decode(event["members"])
            else { return }
            members[roomId] = list
        case "syncState":
            if let raw = event["state"] as? String, let phase = SyncPhase(rawValue: raw) {
                syncPhase = phase
            }
        case "sessionChanged":
            session = decode(event["session"])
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

    func isOwn(_ message: ChatMessage) -> Bool {
        message.authorId == session?.userId
    }

    private func merge(_ message: ChatMessage, into roomId: String) {
        var list = messages[roomId] ?? []
        if let index = list.firstIndex(where: { $0.clientMsgId == message.clientMsgId }) {
            list[index] = message
        } else {
            list.append(message)
        }
        list.sort { $0.date < $1.date }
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

    private func decode<T: Decodable>(_ value: Any?) -> T? {
        guard let value, JSONSerialization.isValidJSONObject(value) else { return nil }
        guard let data = try? JSONSerialization.data(withJSONObject: value) else { return nil }
        return try? JSONDecoder().decode(T.self, from: data)
    }

    private static func sorted(_ rooms: [RoomSummary]) -> [RoomSummary] {
        rooms.sorted { lhs, rhs in
            if lhs.isSpace != rhs.isSpace { return lhs.isSpace && !rhs.isSpace }
            if lhs.activityDate != rhs.activityDate {
                return lhs.activityDate > rhs.activityDate
            }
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
