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

/// Decoded pictures kept for a while, so scrolling back to a row does not
/// download and decode the same file again. The cache empties itself under
/// memory pressure.
final class PictureCache {
    static let shared = PictureCache()

    private let cache = NSCache<NSString, UIImage>()

    private init() {
        cache.countLimit = 80
        cache.totalCostLimit = 40 * 1024 * 1024
    }

    func image(for key: String) -> UIImage? {
        cache.object(forKey: key as NSString)
    }

    func store(_ image: UIImage, for key: String) {
        let width = max(1, image.size.width * image.scale)
        let height = max(1, image.size.height * image.scale)
        cache.setObject(image, forKey: key as NSString, cost: Int(width * height * 4))
    }
}

/// Lets only a few pictures download and decode at the same time. A room full
/// of photos used to start them all at once.
actor PictureGate {
    static let shared = PictureGate(limit: 3)

    private let limit: Int
    private var running = 0
    private var waiting: [CheckedContinuation<Void, Never>] = []

    init(limit: Int) {
        self.limit = max(1, limit)
    }

    private func enter() async {
        if running < limit {
            running += 1
            return
        }
        await withCheckedContinuation { waiting.append($0) }
    }

    private func leave() {
        if waiting.isEmpty {
            running -= 1
        } else {
            waiting.removeFirst().resume()
        }
    }

    func run<T>(_ work: () async -> T) async -> T {
        await enter()
        let value = await work()
        leave()
        return value
    }
}

extension ThumbnailLoader {
    /// Longest side, in pixels, that is still decoded. Anything bigger is
    /// treated as a damaged file instead of risking the memory.
    private static let maxSourcePixels = 200_000_000

    /// Decodes a small picture straight from a file on disk. The full photo is
    /// never held in memory.
    static func image(fromFile url: URL, maxPixel: CGFloat) -> UIImage? {
        let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
        guard let source = CGImageSourceCreateWithURL(url as CFURL, sourceOptions),
              CGImageSourceGetCount(source) > 0
        else {
            return nil
        }
        if let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
           let width = info[kCGImagePropertyPixelWidth] as? Int,
           let height = info[kCGImagePropertyPixelHeight] as? Int,
           width > 0, height > 0, width * height > maxSourcePixels {
            return nil
        }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(max(64, maxPixel)),
        ]
        guard let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else {
            return nil
        }
        return UIImage(cgImage: cgImage)
    }

    /// Downloads one picture to a temporary file, checks the answer and
    /// decodes a small copy. Returns nil for any failure; never traps.
    static func download(url: URL, maxPixel: CGFloat) async -> UIImage? {
        do {
            let (fileURL, response) = try await URLSession.shared.download(from: url)
            defer { try? FileManager.default.removeItem(at: fileURL) }
            if let http = response as? HTTPURLResponse,
               !(200..<300).contains(http.statusCode) {
                return nil
            }
            let size = (try? fileURL.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
            guard size > 0 else { return nil }
            return await Task.detached(priority: .utility) { () -> UIImage? in
                autoreleasepool {
                    ThumbnailLoader.image(fromFile: fileURL, maxPixel: maxPixel)
                }
            }.value
        } catch {
            return nil
        }
    }
}

/// Loads one picture from a short-lived link at a small size.
///
/// The file goes to disk and ImageIO decodes a thumbnail from there, a few
/// pictures at a time, and the result is cached. A failure shows a retry card;
/// it never ends the task or the app.
struct RemoteImage: View {
    let url: URL?
    let maxPixel: CGFloat
    /// Called when the person taps retry. The owner can fetch a fresh link
    /// (the old one may have expired). Without it the same link is tried again.
    var onRetry: (() -> Void)? = nil

    @State private var image: UIImage?
    @State private var failed = false
    @State private var attempt = 0

    var body: some View {
        ZStack {
            if let image {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFit()
            } else if failed {
                // The card is a button, so a second try costs one tap.
                Button {
                    if let onRetry {
                        onRetry()
                    } else {
                        attempt += 1
                    }
                } label: {
                    VStack(spacing: 4) {
                        Image(systemName: "arrow.clockwise")
                            .font(.system(size: 15, weight: .semibold))
                        Text("Picture did not load")
                            .font(.system(size: 11))
                        Text("Tap to retry")
                            .font(.system(size: 11, weight: .semibold))
                    }
                    .foregroundStyle(Theme.muted)
                }
                .buttonStyle(.plain)
            } else {
                ProgressView().tint(Theme.muted)
            }
        }
        .task(id: "\(url?.absoluteString ?? "none")#\(attempt)") {
            await load()
        }
    }

    private func load() async {
        failed = false
        guard let url else {
            // The row has no link yet. Keep the spinner rather than fail.
            image = nil
            return
        }
        let key = "\(url.absoluteString)#\(Int(maxPixel))"
        if let hit = PictureCache.shared.image(for: key) {
            image = hit
            return
        }
        image = nil
        let limit = max(64, maxPixel)
        let decoded = await PictureGate.shared.run { () -> UIImage? in
            if Task.isCancelled { return nil }
            return await ThumbnailLoader.download(url: url, maxPixel: limit)
        }
        // The row went away or the link changed: nothing to show, not a failure.
        if Task.isCancelled { return }
        guard let decoded else {
            failed = true
            return
        }
        PictureCache.shared.store(decoded, for: key)
        image = decoded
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
            .appendingPathComponent("relay-\\(UUID().uuidString).m4a")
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
/// Nothing is fetched and no player is made until the person taps. Every step
/// can fail, and a failure becomes a short label on the row. None of the work
/// is forced, so a bad link or a bad file cannot end the app.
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

    /// Starts the note, or stops it when it is the one that plays. `urlProvider`
    /// runs on the first tap only.
    func toggle(path: String, urlProvider: @escaping @MainActor () async -> URL?) {
        if self.path == path, phase == .loading || phase == .playing {
            stop()
            return
        }
        stop()
        self.path = path
        phase = .loading
        loadTask = Task { [weak self] in
            guard let self else { return }
            let url = await urlProvider()
            guard !Task.isCancelled else { return }
            guard let url else {
                self.fail("Could not reach the file.")
                return
            }
            do {
                let (data, response) = try await URLSession.shared.data(from: url)
                try Task.checkCancellation()
                if let http = response as? HTTPURLResponse,
                   !(200..<300).contains(http.statusCode) {
                    self.fail("The server refused the voice note.")
                    return
                }
                guard !data.isEmpty else {
                    self.fail("The voice note is empty.")
                    return
                }
                try self.start(data: data)
            } catch is CancellationError {
                // The person stopped it. Nothing to show.
            } catch {
                self.fail("Could not play this voice note.")
            }
        }
    }

    private func start(data: Data) throws {
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playback, mode: .default)
        try session.setActive(true)
        let player = try AVAudioPlayer(data: data)
        player.prepareToPlay()
        guard player.play() else {
            throw VoicePlayerError.couldNotStart
        }
        self.player = player
        phase = .playing
        ticker = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.checkEnded()
            }
        }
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
        phase = .failed(text)
    }

    func stop() {
        loadTask?.cancel()
        loadTask = nil
        player?.stop()
        player = nil
        ticker?.invalidate()
        ticker = nil
        phase = .idle
        path = nil
        try? AVAudioSession.sharedInstance().setActive(
            false,
            options: .notifyOthersOnDeactivation
        )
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
