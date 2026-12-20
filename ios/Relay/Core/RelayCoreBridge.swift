import Foundation

/// Thin Swift wrapper over the Rust C ABI (`relay_core.h`).
///
/// Every call blocks on the Rust side, so calls run on a private serial queue
/// and resume a Swift continuation when the JSON envelope comes back. No
/// webview and no JavaScript bridge are involved.
final class RelayCoreBridge {
    private var core: OpaquePointer?
    private let queue = DispatchQueue(label: "dev.relay.core", qos: .userInitiated)

    /// Called on the queue with the decoded event dictionary.
    var onEvent: (([String: Any]) -> Void)?

    init(dataDirectory: URL) throws {
        try FileManager.default.createDirectory(
            at: dataDirectory,
            withIntermediateDirectories: true
        )

        var errorPointer: UnsafeMutablePointer<CChar>?
        let created = dataDirectory.path.withCString { path in
            relay_core_new(path, &errorPointer)
        }

        guard let created else {
            let message = errorPointer.map { String(cString: $0) } ?? "The core could not start."
            if let errorPointer { relay_string_free(errorPointer) }
            throw RelayError.message(message)
        }

        self.core = created
        relay_core_set_event_callback(
            created,
            relayEventCallback,
            Unmanaged.passUnretained(self).toOpaque()
        )
    }

    deinit {
        if let core {
            relay_core_set_event_callback(core, nil, nil)
            relay_core_free(core)
        }
    }

    /// Run one core method and return its `data` payload as a JSON object.
    func call(_ method: String, _ args: [String: Any] = [:]) async throws -> Any? {
        guard let core else { throw RelayError.message("The core is not open.") }

        let payload: String
        if args.isEmpty {
            payload = "{}"
        } else {
            let data = try JSONSerialization.data(withJSONObject: args)
            payload = String(data: data, encoding: .utf8) ?? "{}"
        }

        return try await withCheckedThrowingContinuation { continuation in
            queue.async {
                let raw = method.withCString { methodPointer in
                    payload.withCString { argumentPointer in
                        relay_core_call(core, methodPointer, argumentPointer)
                    }
                }

                guard let raw else {
                    continuation.resume(throwing: RelayError.message("The core did not answer."))
                    return
                }
                defer { relay_string_free(raw) }

                let text = String(cString: raw)
                guard
                    let data = text.data(using: .utf8),
                    let envelope = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
                else {
                    continuation.resume(throwing: RelayError.message("The core sent an invalid reply."))
                    return
                }

                if let ok = envelope["ok"] as? Bool, ok {
                    continuation.resume(returning: envelope["data"])
                } else {
                    let message = envelope["error"] as? String ?? "The core reported an error."
                    continuation.resume(throwing: RelayError.message(message))
                }
            }
        }
    }

    /// Run a method and decode its payload into a Swift model.
    func request<T: Decodable>(_ method: String, _ args: [String: Any] = [:]) async throws -> T {
        let value = try await call(method, args)
        guard let value, JSONSerialization.isValidJSONObject(value) else {
            throw RelayError.message("Empty reply from the core.")
        }
        let data = try JSONSerialization.data(withJSONObject: value)
        return try JSONDecoder().decode(T.self, from: data)
    }

    /// Run a method and ignore the payload.
    func fire(_ method: String, _ args: [String: Any] = [:]) async throws {
        _ = try await call(method, args)
    }

    fileprivate func receive(json: String) {
        guard
            let data = json.data(using: .utf8),
            let event = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return
        }
        onEvent?(event)
    }
}

/// C callback. The context is the bridge instance, kept alive by the app.
private let relayEventCallback: RelayEventCallback = { context, json in
    guard let context, let json else { return }
    let bridge = Unmanaged<RelayCoreBridge>.fromOpaque(context).takeUnretainedValue()
    bridge.receive(json: String(cString: json))
}
