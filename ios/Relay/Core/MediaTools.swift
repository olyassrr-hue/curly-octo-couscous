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

/// Plays one voice note at a time. It streams from the short-lived link, so a
/// long note starts at once.
@MainActor
final class VoicePlayer: ObservableObject {
    @Published private(set) var playingPath: String?

    private var player: AVPlayer?
    private var endObserver: NSObjectProtocol?

    func toggle(path: String, url: URL) {
        if playingPath == path {
            stop()
            return
        }
        stop()
        let item = AVPlayerItem(url: url)
        let player = AVPlayer(playerItem: item)
        self.player = player
        playingPath = path
        endObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemDidPlayToEndTime,
            object: item,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.stop()
            }
        }
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default)
        try? AVAudioSession.sharedInstance().setActive(true)
        player.play()
    }

    func stop() {
        player?.pause()
        player = nil
        playingPath = nil
        if let endObserver {
            NotificationCenter.default.removeObserver(endObserver)
            self.endObserver = nil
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
