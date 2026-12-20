import SwiftUI

/// Minimal call bar shown under the chat header.
///
/// The core owns the call state and sends the signaling frames. When WebRTC and
/// CallKit are wired, this bar keeps the same calls: `RTCPeerConnection` for
/// media and `CXCallController` for the system UI.
struct CallBar: View {
    let call: CallState

    @EnvironmentObject private var app: AppState

    private var statusText: String {
        if call.isRinging {
            return call.isIncoming ? "Incoming call" : "Ringing…"
        }
        if call.isActive {
            return call.isMuted ? "In call · muted" : "In call"
        }
        return "Connecting…"
    }

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: call.isVideo ? "video.fill" : "phone.fill")
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(Theme.text)
                .frame(width: 30, height: 30)
                .background(Theme.composer, in: Circle())

            VStack(alignment: .leading, spacing: 1) {
                Text(call.peerName)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .lineLimit(1)
                Text(statusText)
                    .font(.system(size: 11))
                    .foregroundStyle(Theme.muted)
            }

            Spacer(minLength: 4)

            if call.isIncoming && call.isRinging {
                RoundIconButton(
                    systemName: "xmark",
                    tint: .white,
                    background: Theme.danger,
                    size: 30
                ) {
                    Task { await app.callAction("decline") }
                }
                RoundIconButton(
                    systemName: "checkmark",
                    tint: .white,
                    background: Theme.success,
                    size: 30
                ) {
                    Task { await app.callAction("accept") }
                }
            } else {
                RoundIconButton(
                    systemName: call.isMuted ? "mic.slash.fill" : "mic.fill",
                    tint: call.isMuted ? Theme.danger : Theme.text,
                    size: 30
                ) {
                    Task { await app.toggleMute() }
                }
                RoundIconButton(
                    systemName: "phone.down.fill",
                    tint: .white,
                    background: Theme.danger,
                    size: 30
                ) {
                    Task { await app.callAction("hangup") }
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(Theme.panel)
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(Theme.divider)
                .frame(height: 1)
        }
    }
}
