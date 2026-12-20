import Foundation

/// Thin Swift wrapper around the `relay-core` C ABI.
///
/// Every call runs on one serial queue, because `relay_core_call` blocks. The
/// core pushes `CoreEvent` JSON from its own thread; `onEvent` is called there,
/// so hop to the main actor before touching UI state.
final class RelayCoreBridge {
    private var handle: OpaquePointer?
    private let queue = DispatchQueue(label: "dev.relay.core")

    var onEvent: (([String: Any]) -> Void)?

    init(dataDirectory: URL) throws {
        try FileManager.default.createDirectory(
            at: dataDirectory,
            withIntermediateDirectories: true
        )

        var errorPointer: UnsafeMutablePointer<CChar>?
        let handle = dataDirectory.path.withCString { path in
            relay_core_new(path, &errorPointer)
        }

        if let errorPointer {
            let message = String(cString: errorPointer)
            relay_string_free(errorPointer)
            throw RelayError.message(message)
        }
        guard let handle else {
            throw RelayError.message("The core did not start.")
        }
        self.handle = handle

        let context = Unmanaged.passUnretained(self).toOpaque()
        relay_core_set_event_callback(handle, { context, eventJSON in
            guard let context, let eventJSON else { return }
            let bridge = Unmanaged<RelayCoreBridge>
                .fromOpaque(context)
                .takeUnretainedValue()
            bridge.receive(eventJSON)
        }, context)
    }

    deinit {
        if let handle {
            relay_core_set_event_callback(handle, nil, nil)
            relay_core_free(handle)
        }
    }

    // MARK: - Methods

    func request<T: Decodable>(_ method: String, _ args: [String: Any] = [:]) async throws -> T {
        let data = try await call(method, args)
        guard
            let text = try? JSONSerialization.data(withJSONObject: data),
            let value = try? JSONDecoder().decode(T.self, from: text)
        else {
            throw RelayError.message("The core sent an answer the app cannot read.")
        }
        return value
    }

    func fire(_ method: String, _ args: [String: Any] = [:]) async throws {
        _ = try await call(method, args)
    }

    // MARK: - Internals

    private func call(_ method: String, _ args: [String: Any]) async throws -> Any {
        try await withCheckedThrowingContinuation { continuation in
            queue.async {
                guard let handle = self.handle else {
                    continuation.resume(
                        throwing: RelayError.message("The core is not open.")
                    )
                    return
                }

                let argsData = (try? JSONSerialization.data(withJSONObject: args))
                    ?? Data("{}".utf8)
                let argsText = String(data: argsData, encoding: .utf8) ?? "{}"

                let result = method.withCString { methodPointer in
                    argsText.withCString { argsPointer in
                        relay_core_call(handle, methodPointer, argsPointer)
                    }
                }
                guard let result else {
                    continuation.resume(
                        throwing: RelayError.message("The core returned nothing.")
                    )
                    return
                }

                let text = String(cString: result)
                relay_string_free(result)

                guard
                    let envelope = try? JSONSerialization.jsonObject(with: Data(text.utf8)),
                    let dictionary = envelope as? [String: Any]
                else {
                    continuation.resume(
                        throwing: RelayError.message("The core sent an answer the app cannot read.")
                    )
                    return
                }

                if dictionary["ok"] as? Bool == true {
                    continuation.resume(returning: dictionary["data"] ?? NSNull())
                } else {
                    let message = dictionary["error"] as? String ?? "The core failed."
                    continuation.resume(throwing: RelayError.message(message))
                }
            }
        }
    }

    private func receive(_ eventJSON: UnsafePointer<CChar>) {
        let text = String(cString: eventJSON)
        guard
            let data = text.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: data),
            let dictionary = object as? [String: Any]
        else {
            return
        }
        onEvent?(dictionary)
    }
}
