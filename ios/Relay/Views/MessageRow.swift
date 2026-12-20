import SwiftUI

struct MessageRow: View {
    let message: ChatMessage
    let showHeader: Bool
    let onRetry: () -> Void

    private var timeText: String {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm"
        return formatter.string(from: message.date)
    }

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            if showHeader {
                AvatarView(name: message.senderName, id: message.senderId, size: 36)
            } else {
                Color.clear.frame(width: 36, height: 1)
            }

            VStack(alignment: .leading, spacing: 3) {
                if showHeader {
                    HStack(spacing: 6) {
                        Text(message.senderName)
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundStyle(message.isOwn ? Theme.accent : Theme.text)
                        Text(timeText)
                            .font(.system(size: 11))
                            .foregroundStyle(Theme.muted)
                        if message.isEdited {
                            Text("(edited)")
                                .font(.system(size: 10))
                                .foregroundStyle(Theme.muted)
                        }
                    }
                }

                HStack(alignment: .bottom, spacing: 6) {
                    Text(message.isDeleted ? "This message was deleted." : message.body)
                        .font(.system(size: 15))
                        .foregroundStyle(message.isDeleted ? Theme.muted : Theme.text)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)

                    stateIndicator
                }
            }

            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, showHeader ? 7 : 1)
        .contentShape(Rectangle())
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
