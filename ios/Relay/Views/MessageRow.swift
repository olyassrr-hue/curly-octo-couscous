import SwiftUI

/// One line in the stream: words, a picture, a voice note, or a picture with a
/// caption.
struct MessageRow: View {
    @EnvironmentObject private var app: AppState
    @EnvironmentObject private var voice: VoicePlayer

    let message: ChatMessage
    let isOwn: Bool
    let showHeader: Bool
    let onRetry: () -> Void

    @State private var fileURL: URL?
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
        .task(id: message.mediaPath) {
            guard let path = message.mediaPath else { return }
            fileURL = await app.mediaURL(path)
        }
        .fullScreenCover(isPresented: $showingPicture) {
            ZStack {
                Color.black.ignoresSafeArea()
                AsyncImage(url: fileURL) { phase in
                    if let image = phase.image {
                        image.resizable().scaledToFit()
                    } else {
                        ProgressView().tint(.white)
                    }
                }
                .ignoresSafeArea()
                .onTapGesture { showingPicture = false }
            }
        }
    }

    // MARK: - Files

    private var picture: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 12).fill(Theme.composer)
            if let fileURL {
                AsyncImage(url: fileURL) { phase in
                    if let image = phase.image {
                        image.resizable().scaledToFit()
                    } else if phase.error != nil {
                        Label("Picture did not load", systemImage: "photo")
                            .font(.system(size: 12))
                            .foregroundStyle(Theme.muted)
                    } else {
                        ProgressView().tint(Theme.muted)
                    }
                }
            } else {
                ProgressView().tint(Theme.muted)
            }
        }
        .frame(width: 220, height: 220)
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .onTapGesture {
            if fileURL != nil { showingPicture = true }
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
                Text(message.durationText)
                    .font(.system(size: 11))
                    .foregroundStyle(Theme.muted)
            }
        }
        .padding(8)
        .background(Theme.composer, in: RoundedRectangle(cornerRadius: 14))
    }

    private var isPlaying: Bool {
        voice.playingPath == message.mediaPath
    }

    private func toggleVoice() {
        guard let path = message.mediaPath else { return }
        if let fileURL {
            voice.toggle(path: path, url: fileURL)
            return
        }
        Task {
            guard let url = await app.mediaURL(path) else { return }
            fileURL = url
            voice.toggle(path: path, url: url)
        }
    }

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
