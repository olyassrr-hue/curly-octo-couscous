import AVFoundation
import ImageIO
import SwiftUI
import UIKit

/// Problems that can happen while a picture is prepared for sending.
enum PhotoError: LocalizedError {
    case emptyImage
    case unreadable
    case encodeFailed

    var errorDescription: String? {
        switch self {
        case .emptyImage:
            return "The picture has no data."
        case .unreadable:
            return "The picture format is not supported."
        case .encodeFailed:
            return "The picture could not be turned into a JPEG file."
        }
    }
}

/// Decodes and shrinks a picture before it goes to the network. The work uses
/// ImageIO, so a large photo never fills the memory.
enum PhotoTools {
    /// Longest side of a sent picture, in pixels.
    static let maxSide: CGFloat = 1280
    /// JPEG quality of a sent picture.
    static let quality: CGFloat = 0.8

    /// Shrinks JPEG or PNG data to `maxSide` and returns JPEG data.
    static func downsampledJPEG(
        _ data: Data,
        maxSide: CGFloat = PhotoTools.maxSide,
        quality: CGFloat = PhotoTools.quality
    ) throws -> Data {
        guard !data.isEmpty else { throw PhotoError.emptyImage }
        let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
        guard let source = CGImageSourceCreateWithData(data as CFData, sourceOptions) else {
            throw PhotoError.unreadable
        }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(maxSide),
        ]
        guard let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else {
            throw PhotoError.unreadable
        }
        let image = UIImage(cgImage: cgImage)
        guard let jpeg = image.jpegData(compressionQuality: quality) else {
            throw PhotoError.encodeFailed
        }
        return jpeg
    }

    /// Shrinks an in-memory picture (the camera) and returns JPEG data.
    static func jpegData(
        from image: UIImage,
        maxSide: CGFloat = PhotoTools.maxSide,
        quality: CGFloat = PhotoTools.quality
    ) throws -> Data {
        let small = image.scaledToMaxSide(maxSide)
        guard let jpeg = small.jpegData(compressionQuality: quality) else {
            throw PhotoError.encodeFailed
        }
        return jpeg
    }
}

/// Decodes image bytes into a small UIImage without a full-size bitmap.
enum ThumbnailLoader {
    static func image(from data: Data, maxPixel: CGFloat) -> UIImage? {
        guard !data.isEmpty else { return nil }
        let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
        guard let source = CGImageSourceCreateWithData(data as CFData, sourceOptions) else {
            return nil
        }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(maxPixel),
        ]
        guard let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else {
            return nil
        }
        return UIImage(cgImage: cgImage)
    }
}

/// Reads the bytes of one file. A refused status or an empty answer gives
/// nil, so the caller can try the next link.
enum RemoteFile {
    static func data(from url: URL) async throws -> Data? {
        let (data, response) = try await URLSession.shared.data(from: url)
        if let http = response as? HTTPURLResponse, !(200..<299).contains(http.statusCode) {
            return nil
        }
        guard !data.isEmpty else { return nil }
        return data
    }

    /// The file type a name or a path carries. Used when a row has no MIME
    /// type, so the player still knows the format.
    static func fileExtension(_ text: String?) -> String {
        guard let text else { return "" }
        let clean = text.split(separator: "?").first.map(String.init) ?? text
        return (clean as NSString).pathExtension.lowercased()
    }
}

/// A decoded picture that travels back from the decode task. The value owns
/// its image and nobody else reads it, so the hand-over is safe.
struct DecodedPicture: @unchecked Sendable {
    let image: UIImage?

    init(_ image: UIImage?) {
        self.image = image
    }
}

/// Loads one picture from the first link that answers at a small size.
///
/// Nothing is forced. A bad link, a refused status, empty bytes or bytes that
/// are not a picture all end in a short "Tap to retry" card.
struct RemoteImage: View {
    let urls: [URL]
    let maxPixel: CGFloat

    @State private var image: UIImage?
    @State private var failed = false
    @State private var attempt = 0

    private var key: String {
        urls.map(\.absoluteString).joined(separator: "|")
    }

    var body: some View {
        ZStack {
            if let image {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFit()
            } else if failed {
                Button {
                    attempt += 1
                } label: {
                    VStack(spacing: 4) {
                        Image(systemName: "arrow.clockwise")
                            .font(.system(size: 15, weight: .semibold))
                        Text("Picture did not load")
                            .font(.system(size: 11))
                        Text("Tap to retry")
                            .font(.system(size: 10))
                    }
                    .foregroundStyle(Theme.muted)
                    .multilineTextAlignment(.center)
                }
                .buttonStyle(.plain)
            } else {
                ProgressView().tint(Theme.muted)
            }
        }
        .task(id: "\(key)#\(attempt)") {
            await load()
        }
    }

    private func load() async {
        image = nil
        failed = false
        guard !urls.isEmpty else {
            // The row has no link yet. Keep the spinner rather than fail.
            return
        }
        do {
            let limit = max(64, maxPixel)
            for url in urls {
                try Task.checkCancellation()
                guard let data = try await RemoteFile.data(from: url) else { continue }
                try Task.checkCancellation()
                let decoded = await Task.detached(priority: .utility) {
                    DecodedPicture(ThumbnailLoader.image(from: data, maxPixel: limit))
                }.value
                try Task.checkCancellation()
                if let picture = decoded.image {
                    image = picture
                    return
                }
            }
            failed = true
        } catch is CancellationError {
            // The row went away. Nothing to show.
        } catch {
            failed = true
        }
    }
}

/// Camera sheet. iOS has no SwiftUI camera, so this wraps the UIKit picker.
struct CameraPicker: UIViewControllerRepresentable {
    let onPicked: (UIImage) -> Void
    let onCancel: () -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let controller = UIImagePickerController()
        controller.delegate = context.coordinator
        if UIImagePickerController.isSourceTypeAvailable(.camera) {
            controller.sourceType = .camera
        } else {
            controller.sourceType = .photoLibrary
        }
        return controller
    }

    func updateUIViewController(_ controller: UIImagePickerController, context: Context) {}

    func makeCoordinator() -> Coordinator {
        Coordinator(onPicked: onPicked, onCancel: onCancel)
    }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let onPicked: (UIImage) -> Void
        let onCancel: () -> Void

        init(onPicked: @escaping (UIImage) -> Void, onCancel: @escaping () -> Void) {
            self.onPicked = onPicked
            self.onCancel = onCancel
        }

        func imagePickerController(
            _ picker: UIImagePickerController,
            didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]
        ) {
            if let image = info[.originalImage] as? UIImage {
                onPicked(image)
            } else {
                onCancel()
            }
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
            onCancel()
        }
    }
}

/// Records one voice note into a temporary `.m4a` file.
@MainActor
final class VoiceRecorder: ObservableObject {
    @Published private(set) var isRecording = false
    @Published private(set) var seconds = 0

    private var recorder: AVAudioRecorder?
    private var fileURL: URL?
    private var ticker: Timer?

    /// Asks for the microphone the first time, then starts.
    func start() async -> Bool {
        let granted = await withCheckedContinuation { continuation in
            AVAudioSession.sharedInstance().requestRecordPermission { allowed in
                continuation.resume(returning: allowed)
            }
        }
        guard granted else { return false }

        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(
            .playAndRecord,
            mode: .default,
            options: [.defaultToSpeaker, .allowBluetooth]
        )
        try? session.setActive(true)

        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("relay-\(UUID().uuidString).m4a")
        let settings: [String: Any] = [
            AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
            AVSampleRateKey: 44_100,
            AVNumberOfChannelsKey: 1,
            AVEncoderAudioQualityKey: AVAudioQuality.medium.rawValue,
        ]
        guard let recorder = try? AVAudioRecorder(url: url, settings: settings) else {
            return false
        }

        fileURL = url
        self.recorder = recorder
        recorder.record()
        isRecording = true
        seconds = 0
        ticker = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.seconds += 1
            }
        }
        return true
    }

    /// Stops and returns the file with its length in milliseconds.
    func stop() -> (url: URL, milliseconds: Int)? {
        guard let recorder, let fileURL else { return nil }
        let length = recorder.currentTime
        recorder.stop()
        ticker?.invalidate()
        ticker = nil
        isRecording = false
        seconds = 0
        self.recorder = nil
        self.fileURL = nil
        try? AVAudioSession.sharedInstance().setActive(
            false,
            options: .notifyOthersOnDeactivation
        )
        guard length >= 0.3 else {
            try? FileManager.default.removeItem(at: fileURL)
            return nil
        }
        return (fileURL, max(300, Int(length * 1000)))
    }

    func cancel() {
        recorder?.stop()
        ticker?.invalidate()
        ticker = nil
        isRecording = false
        seconds = 0
        recorder = nil
        if let fileURL {
            try? FileManager.default.removeItem(at: fileURL)
        }
        fileURL = nil
        try? AVAudioSession.sharedInstance().setActive(
            false,
            options: .notifyOthersOnDeactivation
        )
    }
}

/// Plays one voice note at a time.
///
/// Opening a room does nothing here: no link, no download and no player until
/// a tap. Each link is tried in turn. The file is written to a temporary
/// folder and the player is made inside `do`/`catch`, so a bad link or a bad
/// file becomes a short message on the row and never ends the app.
@MainActor
final class VoicePlayer: ObservableObject {
    enum Phase: Equatable {
        case idle
        case loading
        case playing
        case failed(String)
    }

    /// The note that holds the player, or nil when nothing plays.
    @Published private(set) var path: String?
    @Published private(set) var phase: Phase = .idle

    private var player: AVAudioPlayer?
    private var loadTask: Task<Void, Never>?
    private var ticker: Timer?
    private var tempFile: URL?

    /// Starts the note, or stops it when it is the one that plays.
    func toggle(
        path: String,
        name: String?,
        urlProvider: @escaping @MainActor () async -> [URL]
    ) {
        if self.path == path, phase == .loading || phase == .playing {
            stop()
            return
        }
        stop()
        self.path = path
        phase = .loading
        loadTask = Task { [weak self] in
            guard let self else { return }
            let links = await urlProvider()
            guard !Task.isCancelled else { return }
            guard !links.isEmpty else {
                self.fail("Could not reach the file.")
                return
            }
            var reason = "Could not play this voice note."
            for url in links {
                do {
                    guard let data = try await RemoteFile.data(from: url) else {
                        reason = "The server refused the voice note."
                        continue
                    }
                    try Task.checkCancellation()
                    try self.start(data: data, name: name, path: path)
                    return
                } catch is CancellationError {
                    return
                } catch {
                    reason = Self.reason(for: error)
                }
            }
            self.fail(reason)
        }
    }

    private func start(data: Data, name: String?, path: String) throws {
        let file = try Self.write(data: data, name: name ?? path)
        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playback, mode: .default)
            try session.setActive(true)
            let player = try AVAudioPlayer(contentsOf: file)
            player.prepareToPlay()
            guard player.play() else {
                throw VoicePlayerError.couldNotStart
            }
            self.player = player
            tempFile = file
            phase = .playing
            ticker = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) {
                [weak self] _ in
                Task { @MainActor in
                    self?.checkEnded()
                }
            }
        } catch {
            try? FileManager.default.removeItem(at: file)
            throw error
        }
    }

    /// Writes the bytes to a temporary file whose ending names the format.
    /// The ending comes from the file name or the stored path when the row has
    /// no MIME type.
    private static func write(data: Data, name: String) throws -> URL {
        let found = RemoteFile.fileExtension(name)
        let ending = found.isEmpty ? "m4a" : found
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("relay-play-\(UUID().uuidString).\(ending)")
        try data.write(to: url, options: .atomic)
        return url
    }

    private static func reason(for error: Error) -> String {
        if let voice = error as? VoicePlayerError, let text = voice.errorDescription {
            return text
        }
        return "Could not play this voice note."
    }

    private func checkEnded() {
        guard let player else { return }
        if !player.isPlaying {
            stop()
        }
    }

    /// Keeps the row, so the reason shows next to the note.
    private func fail(_ text: String) {
        player?.stop()
        player = nil
        ticker?.invalidate()
        ticker = nil
        removeTempFile()
        phase = .failed(text)
    }

    func stop() {
        loadTask?.cancel()
        loadTask = nil
        player?.stop()
        player = nil
        ticker?.invalidate()
        ticker = nil
        removeTempFile()
        phase = .idle
        path = nil
        try? AVAudioSession.sharedInstance().setActive(
            false,
            options: .notifyOthersOnDeactivation
        )
    }

    private func removeTempFile() {
        if let tempFile {
            try? FileManager.default.removeItem(at: tempFile)
        }
        tempFile = nil
    }
}

enum VoicePlayerError: LocalizedError {
    case couldNotStart

    var errorDescription: String? {
        switch self {
        case .couldNotStart: return "The voice note did not start."
        }
    }
}

extension UIImage {
    /// Keeps a picture under a sensible size before it goes to the network.
    func scaledToMaxSide(_ maxSide: CGFloat) -> UIImage {
        let side = max(size.width, size.height)
        guard side > maxSide else { return self }
        let scale = maxSide / side
        let target = CGSize(width: size.width * scale, height: size.height * scale)
        let format = UIGraphicsImageRendererFormat.default()
        format.scale = 1
        return UIGraphicsImageRenderer(size: target, format: format).image { _ in
            draw(in: CGRect(origin: .zero, size: target))
        }
    }
}
