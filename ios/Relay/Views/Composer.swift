import PhotosUI
import SwiftUI
import UIKit

/// Bottom composer: words, a picture from the library, the camera, or a voice
/// note. It sits in the safe area, so the keyboard pushes it up by itself.
struct Composer: View {
    @Binding var text: String
    @FocusState.Binding var isFocused: Bool
    let placeholder: String
    let isBusy: Bool
    let onSend: () -> Void
    let onSendPhoto: (Data) -> Void
    let onSendVoice: (URL, Int) -> Void

    @StateObject private var recorder = VoiceRecorder()
    @State private var pickerItem: PhotosPickerItem?
    @State private var showingSources = false
    @State private var showingLibrary = false
    @State private var showingCamera = false
    @State private var showingMicDenied = false
    @State private var photoError: String?
    @State private var isLoadingPhoto = false

    private var photoErrorBinding: Binding<Bool> {
        Binding(
            get: { photoError != nil },
            set: { presented in
                if !presented { photoError = nil }
            }
        )
    }

    private var canSend: Bool {
        !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private var timerText: String {
        String(format: "%d:%02d", recorder.seconds / 60, recorder.seconds % 60)
    }

    var body: some View {
        HStack(alignment: .bottom, spacing: 8) {
            if recorder.isRecording {
                recordingBar
            } else {
                sourceButton
                textField
                trailingButton
            }
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
        .padding(.bottom, 6)
        .background(Theme.background)
        .overlay(alignment: .top) {
            Rectangle()
                .fill(Theme.divider)
                .frame(height: 1)
        }
        .confirmationDialog("Send a file", isPresented: $showingSources, titleVisibility: .visible) {
            Button("Photo library") { showingLibrary = true }
            Button("Camera") { showingCamera = true }
            Button("Cancel", role: .cancel) {}
        }
        .photosPicker(isPresented: $showingLibrary, selection: $pickerItem, matching: .images)
        .onChange(of: pickerItem) { item in
            guard let item else { return }
            isLoadingPhoto = true
            Task {
                await load(item)
                isLoadingPhoto = false
            }
        }
        .fullScreenCover(isPresented: $showingCamera) {
            CameraPicker(
                onPicked: { image in
                    showingCamera = false
                    send(image: image)
                },
                onCancel: { showingCamera = false }
            )
            .ignoresSafeArea()
        }
        .alert("No microphone access", isPresented: $showingMicDenied) {
            Button("OK", role: .cancel) {}
        } message: {
            Text("Open Settings, then Relay, and turn on Microphone.")
        }
        .alert("Could not send the picture", isPresented: photoErrorBinding) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(photoError ?? "")
        }
    }

    // MARK: - Pieces

    private var sourceButton: some View {
        Button {
            showingSources = true
        } label: {
            ZStack {
                Circle().fill(Theme.composer)
                if isBusy || isLoadingPhoto {
                    ProgressView().tint(Theme.muted)
                } else {
                    Image(systemName: "plus")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(Theme.text)
                }
            }
            .frame(width: 34, height: 34)
        }
        .buttonStyle(.plain)
        .disabled(isBusy || recorder.isRecording)
    }

    private var textField: some View {
        TextField(placeholder, text: $text, axis: .vertical)
            .focused($isFocused)
            .lineLimit(1...5)
            .textFieldStyle(.plain)
            .font(.system(size: 16))
            .foregroundStyle(Theme.text)
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(Theme.composer, in: RoundedRectangle(cornerRadius: 18))
            .submitLabel(.send)
            .onSubmit(send)
    }

    @ViewBuilder
    private var trailingButton: some View {
        if canSend {
            Button(action: send) {
                Image(systemName: "paperplane.fill")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 34, height: 34)
                    .background(Theme.accent, in: Circle())
            }
            .buttonStyle(.plain)
        } else {
            Button {
                startRecording()
            } label: {
                Image(systemName: "mic.fill")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .frame(width: 34, height: 34)
                    .background(Theme.composer, in: Circle())
            }
            .buttonStyle(.plain)
            .disabled(isBusy)
        }
    }

    private var recordingBar: some View {
        HStack(spacing: 10) {
            Circle()
                .fill(Theme.danger)
                .frame(width: 10, height: 10)
            Text(timerText)
                .font(.system(size: 15, weight: .semibold, design: .monospaced))
                .foregroundStyle(Theme.text)
            Text("Recording")
                .font(.system(size: 13))
                .foregroundStyle(Theme.muted)
            Spacer(minLength: 4)
            Button {
                recorder.cancel()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Theme.muted)
                    .frame(width: 32, height: 32)
                    .background(Theme.background, in: Circle())
            }
            .buttonStyle(.plain)
            Button {
                finishRecording()
            } label: {
                Image(systemName: "checkmark")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 32, height: 32)
                    .background(Theme.accent, in: Circle())
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Theme.composer, in: RoundedRectangle(cornerRadius: 18))
    }

    // MARK: - Actions

    private func send() {
        guard canSend else { return }
        onSend()
        isFocused = true
    }

    /// Reads the selected item, shrinks it, then hands JPEG data to the room.
    /// Every step can fail, so each one is guarded and any failure shows an
    /// alert in place of a crash.
    @MainActor
    private func load(_ item: PhotosPickerItem) async {
        defer { pickerItem = nil }
        do {
            guard let raw = try await item.loadTransferable(type: Data.self) else {
                throw PhotoError.unreadable
            }
            try Task.checkCancellation()
            // Shrink off the main actor so a big photo never blocks the screen.
            let data = try await Task.detached(priority: .userInitiated) {
                try autoreleasepool {
                    try PhotoTools.downsampledJPEG(raw)
                }
            }.value
            try Task.checkCancellation()
            guard !data.isEmpty else { throw PhotoError.emptyImage }
            onSendPhoto(data)
        } catch is CancellationError {
            // The view went away. Nothing more to do.
        } catch {
            photoError = Self.text(for: error)
        }
    }

    @MainActor
    private func send(image: UIImage) {
        do {
            let data = try PhotoTools.jpegData(from: image)
            guard !data.isEmpty else { throw PhotoError.emptyImage }
            onSendPhoto(data)
        } catch {
            photoError = Self.text(for: error)
        }
    }

    private static func text(for error: Error) -> String {
        if let photo = error as? PhotoError, let message = photo.errorDescription {
            return message
        }
        return error.localizedDescription
    }

    private func startRecording() {
        Task {
            if await recorder.start() == false {
                showingMicDenied = true
            }
        }
    }

    private func finishRecording() {
        guard let result = recorder.stop() else { return }
        onSendVoice(result.url, result.milliseconds)
    }
}
