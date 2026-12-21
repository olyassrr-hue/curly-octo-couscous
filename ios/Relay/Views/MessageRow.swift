import SwiftUI
import UIKit

/// One line in the stream: words, a picture, a voice note, or a picture with a
/// caption.
struct MessageRow: View {
    @EnvironmentObject private var app: AppState
    @EnvironmentObject private var voice: VoicePlayer

    let message: ChatMessage
    let isOwn: Bool
    let showHeader: Bool
    let onRetry: () -> Void

    /// Where the picture link stands. A failure becomes a card, never a stop.
    private enum LinkState: Equatable {
        case pending
        case ready(URL)
        case missing
    }

    @State private var pictureLink: LinkState = .pending
    @State private var showingPicture = false

    private var timeText: String {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm"
        return formatter.string(from: message.date)
    }

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            if showHeader {
                AvatarView(name: message.authorName, id: message.authorId, size: 36)
            } else {
                Color.clear.frame(width: 36, height: 1)
            }

            VStack(alignment: .leading, spacing: 4) {
                if showHeader {
                    HStack(spacing: 6) {
                        Text(message.authorName)
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundStyle(isOwn ? Theme.accent : Theme.text)
                        Text(timeText)
                            .font(.system(size: 11))
                            .foregroundStyle(Theme.muted)
                    }
                }

                HStack(alignment: .bottom, spacing: 6) {
                    VStack(alignment: .leading, spacing: 5) {
                        if message.isImage {
                            picture
                        } else if message.isAudio {
                            voiceNote
                        } else if message.isUnknownFile {
                            unknownFile
                        }
                        if !message.body.isEmpty {
                            Text(message.body)
                                .font(.system(size: 15))
                                .foregroundStyle(Theme.text)
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }

                    stateIndicator
                }
            }

            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, showHeader ? 7 : 1)
        .contentShape(Rectangle())
        .task(id: "\(message.id)#\(message.mediaFile ?? "")") {
            // Only a picture loads before a tap. A voice note waits for it.
            guard message.isImage else { return }
            await loadPictureLink()
        }
        .fullScreenCover(isPresented: $showingPicture) {
            ZStack {
                Color.black.ignoresSafeArea()
                if case .ready(let url) = pictureLink {
                    RemoteImage(url: url, maxPixel: 1600, onRetry: refreshPictureLink)
                        .ignoresSafeArea()
                }
            }
            .onTapGesture { showingPicture = false }
        }
    }

    // MARK: - Files

    private var picture: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 12).fill(Theme.composer)
            switch pictureLink {
            case .ready(let url):
                RemoteImage(url: url, maxPixel: 440, onRetry: refreshPictureLink)
            case .pending:
                ProgressView().tint(Theme.muted)
            case .missing:
                mediaProblem(title: "Picture did not load") {
                    refreshPictureLink()
                }
            }
        }
        .frame(width: 220, height: 220)
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .onTapGesture {
            if case .ready = pictureLink {
                showingPicture = true
            }
        }
    }

    private var voiceNote: some View {
        HStack(spacing: 10) {
            Button(action: toggleVoice) {
                Image(systemName: isPlaying ? "pause.fill" : "play.fill")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 32, height: 32)
                    .background(Theme.accent, in: Circle())
            }
            .buttonStyle(.plain)

            VStack(alignment: .leading, spacing: 2) {
                Text("Voice note")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Theme.text)
                // The length comes from the row, so it shows at once.
                Text(voiceLengthText)
                    .font(.system(size: 11))
                    .foregroundStyle(Theme.muted)
            }

            switch voicePhase {
            case .loading:
                ProgressView().controlSize(.small).tint(Theme.muted)
            case .failed:
                Button("Retry", action: toggleVoice)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(Theme.danger)
                    .buttonStyle(.plain)
            case .playing, .idle, .none:
                EmptyView()
            }
        }
        .padding(8)
        .background(Theme.composer, in: RoundedRectangle(cornerRadius: 14))
    }

    private var unknownFile: some View {
        mediaProblem(title: "This file cannot be shown")
    }

    private func mediaProblem(title: String, action: (() -> Void)? = nil) -> some View {
        VStack(spacing: 5) {
            Image(systemName: "exclamationmark.triangle")
                .font(.system(size: 15, weight: .semibold))
            Text(title)
                .font(.system(size: 11))
                .multilineTextAlignment(.center)
            if let action {
                Button("Tap to retry", action: action)
                    .font(.system(size: 11, weight: .semibold))
                    .buttonStyle(.plain)
            }
        }
        .foregroundStyle(Theme.muted)
        .padding(8)
    }

    // MARK: - Links and playback

    private var voiceKey: String {
        message.mediaFile ?? "message:\(message.id)"
    }

    private var isPlaying: Bool {
        voice.path == voiceKey && voice.phase == .playing
    }

    private var voicePhase: VoicePlayer.Phase? {
        voice.path == voiceKey ? voice.phase : nil
    }

    private var voiceLengthText: String {
        if let phase = voicePhase, case .failed(let reason) = phase, !reason.isEmpty {
            return reason
        }
        return message.durationText
    }

    /// The old link may have expired, so forget it and ask for a new one.
    private func refreshPictureLink() {
        if let path = message.mediaFile {
            app.forgetMediaURL(path)
        }
        Task { await loadPictureLink(force: true) }
    }

    private func loadPictureLink(force: Bool = false) async {
        if force {
            pictureLink = .pending
        }
        guard let url = await app.mediaURL(for: message) else {
            pictureLink = .missing
            return
        }
        pictureLink = .ready(url)
    }

    /// The link and the file are fetched here, on the first tap and not before.
    private func toggleVoice() {
        voice.toggle(path: voiceKey) {
            await app.mediaURL(for: message)
        }
    }

    // MARK: - Delivery state

    @ViewBuilder
    private var stateIndicator: some View {
        switch message.sendState {
        case .sending:
            Image(systemName: "clock")
                .font(.system(size: 10))
                .foregroundStyle(Theme.muted)
                .padding(.bottom, 3)
        case .failed:
            Button(action: onRetry) {
                HStack(spacing: 3) {
                    Image(systemName: "arrow.clockwise")
                    Text("Retry")
                }
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(Theme.danger)
            }
            .buttonStyle(.plain)
            .padding(.bottom, 2)
        case .sent:
            EmptyView()
        }
    }
}
