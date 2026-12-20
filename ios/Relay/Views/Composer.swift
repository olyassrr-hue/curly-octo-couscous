import SwiftUI

/// Bottom composer. It sits in the safe area, so the native keyboard pushes it
/// up without any manual offset math.
struct Composer: View {
    @Binding var text: String
    @FocusState.Binding var isFocused: Bool
    let placeholder: String
    let onSend: () -> Void
    let onLoadOlder: () -> Void

    private var canSend: Bool {
        !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: some View {
        HStack(alignment: .bottom, spacing: 8) {
            RoundIconButton(systemName: "arrow.up.circle", size: 34) {
                onLoadOlder()
            }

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

            Button(action: send) {
                Image(systemName: "paperplane.fill")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 34, height: 34)
                    .background(canSend ? Theme.accent : Theme.composer, in: Circle())
            }
            .buttonStyle(.plain)
            .disabled(!canSend)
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
    }

    private func send() {
        guard canSend else { return }
        onSend()
        isFocused = true
    }
}
