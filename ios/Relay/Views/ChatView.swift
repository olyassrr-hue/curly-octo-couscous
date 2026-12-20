import SwiftUI

struct ChatView: View {
    let room: RoomSummary

    @EnvironmentObject private var app: AppState
    @State private var draft = ""
    @FocusState private var composerFocused: Bool

    private var messages: [ChatMessage] {
        app.messages[room.id] ?? []
    }

    private var members: [MemberSummary] {
        let list = app.roomMembers(room.id)
        return list.isEmpty ? [] : list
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
            if let call = app.call, call.roomId == room.id {
                CallBar(call: call)
            }
            messageList
        }
        .background(Theme.chat)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Composer(
                text: $draft,
                isFocused: $composerFocused,
                placeholder: "Message #\(room.name)",
                onSend: send,
                onLoadOlder: { Task { await app.loadOlder(roomId: room.id) } }
            )
        }
        .toolbar(.hidden, for: .navigationBar)
        .task(id: room.id) {
            await app.open(roomId: room.id)
        }
    }

    // MARK: - Header

    private var header: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(room.name)
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .lineLimit(1)
                HStack(spacing: 5) {
                    Circle()
                        .fill(syncColor)
                        .frame(width: 6, height: 6)
                    Text(detailLine)
                        .font(.system(size: 12))
                        .foregroundStyle(Theme.muted)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: 4)

            RoundIconButton(systemName: "phone.fill") {
                Task { await app.startCall(in: room.id, video: false) }
            }
            RoundIconButton(systemName: "video.fill") {
                Task { await app.startCall(in: room.id, video: true) }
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

    private var detailLine: String {
        let count = members.isEmpty ? Int(room.members) : members.count
        let countText = count == 1 ? "1 member" : "\(count) members"
        return "\(app.syncPhase.label) · \(countText)"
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
            .onAppear { scrollToBottom(proxy, animated: false) }
            .onChange(of: messages.count) { _ in scrollToBottom(proxy, animated: true) }
            .onChange(of: messages.last?.id) { _ in scrollToBottom(proxy, animated: true) }
        }
    }

    private func showsHeader(at index: Int) -> Bool {
        guard index > 0 else { return true }
        let previous = messages[index - 1]
        let current = messages[index]
        if previous.senderId != current.senderId { return true }
        return current.timestampMs &- previous.timestampMs > 5 * 60 * 1000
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
