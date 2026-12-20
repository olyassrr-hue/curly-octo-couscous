import SwiftUI
import UIKit

struct ChatView: View {
    let room: RoomSummary

    @EnvironmentObject private var app: AppState
    @StateObject private var voice = VoicePlayer()
    @State private var draft = ""
    @State private var copied = false
    @FocusState private var composerFocused: Bool

    private var messages: [ChatMessage] {
        app.messages[room.id] ?? []
    }

    private var memberCount: Int {
        let live = app.roomMembers(room.id).count
        return live > 0 ? live : room.memberCount
    }

    private var syncColor: Color {
        switch app.syncPhase {
        case .connected: return Theme.success
        case .connecting: return Theme.warning
        case .offline, .error: return Theme.danger
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            messageList
        }
        .background(Theme.chat)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Composer(
                text: $draft,
                isFocused: $composerFocused,
                placeholder: "Message #\(room.name)",
                isBusy: app.isUploadingFile,
                onSend: send,
                onSendPhoto: { data in
                    Task { await app.sendPhoto(data, in: room.id) }
                },
                onSendVoice: { url, durationMs in
                    Task { await app.sendVoiceNote(url, durationMs: durationMs, in: room.id) }
                }
            )
        }
        .toolbar(.hidden, for: .navigationBar)
        .task(id: room.id) {
            await app.open(roomId: room.id)
        }
        .onDisappear {
            app.closeRoom()
            voice.stop()
        }
    }

    // MARK: - Header

    private var header: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 5) {
                    if room.isPrivate {
                        Image(systemName: "lock.fill")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(Theme.muted)
                    }
                    Text(room.name)
                        .font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                }
                HStack(spacing: 5) {
                    Circle()
                        .fill(syncColor)
                        .frame(width: 6, height: 6)
                    Text("\(app.syncPhase.label) · \(memberCount) member\(memberCount == 1 ? "" : "s")")
                        .font(.system(size: 12))
                        .foregroundStyle(Theme.muted)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: 4)

            Menu {
                Button(copied ? "Code copied" : "Copy invite code") {
                    UIPasteboard.general.string = room.inviteCode
                    copied = true
                }
                Button("Refresh") { Task { await app.refreshRooms() } }
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(Theme.muted)
                    .frame(width: 34, height: 34)
                    .background(Theme.composer, in: Circle())
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(Theme.background)
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(Theme.divider)
                .frame(height: 1)
        }
    }

    // MARK: - Message stream

    private var messageList: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if messages.isEmpty {
                        VStack(spacing: 8) {
                            Image(systemName: "hand.wave")
                                .font(.system(size: 32, weight: .light))
                                .foregroundStyle(Theme.muted)
                            Text("This is the start of #\(room.name).")
                                .font(.subheadline)
                                .foregroundStyle(Theme.muted)
                            if let topic = room.topic, !topic.isEmpty {
                                Text(topic)
                                    .font(.footnote)
                                    .foregroundStyle(Theme.muted.opacity(0.8))
                                    .multilineTextAlignment(.center)
                            }
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 50)
                    }

                    ForEach(Array(messages.enumerated()), id: \.element.id) { index, message in
                        MessageRow(
                            message: message,
                            isOwn: app.isOwn(message),
                            showHeader: showsHeader(at: index),
                            onRetry: { Task { await app.retry(message) } }
                        )
                        .id(message.id)
                    }

                    Color.clear
                        .frame(height: 1)
                        .id("bottom")
                }
                .padding(.vertical, 8)
            }
            .scrollDismissesKeyboard(.interactively)
            .background(Theme.chat)
            .environmentObject(voice)
            .onAppear { scrollToBottom(proxy, animated: false) }
            .onChange(of: messages.count) { _ in scrollToBottom(proxy, animated: true) }
            .onChange(of: messages.last?.id) { _ in scrollToBottom(proxy, animated: true) }
        }
    }

    private func showsHeader(at index: Int) -> Bool {
        guard index > 0 else { return true }
        let previous = messages[index - 1]
        let current = messages[index]
        if previous.authorId != current.authorId { return true }
        return current.date.timeIntervalSince(previous.date) > 5 * 60
    }

    private func scrollToBottom(_ proxy: ScrollViewProxy, animated: Bool) {
        if animated {
            withAnimation(.easeOut(duration: 0.18)) {
                proxy.scrollTo("bottom", anchor: .bottom)
            }
        } else {
            proxy.scrollTo("bottom", anchor: .bottom)
        }
    }

    // MARK: - Actions

    private func send() {
        let text = draft
        draft = ""
        Task {
            await app.send(text: text, in: room.id)
        }
    }
}
