import SwiftUI

/// Server address + access token. The core stores the token session and caches
/// rooms locally, so the next launch skips this screen.
struct ConnectView: View {
    @EnvironmentObject private var app: AppState

    @State private var serverUrl = "https://"
    @State private var token = ""
    @State private var displayName = ""

    private var canSubmit: Bool {
        token.trimmingCharacters(in: .whitespaces).count > 2
            && serverUrl.contains("://")
            && !app.isWorking
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Relay")
                        .font(.system(size: 38, weight: .bold))
                        .foregroundStyle(Theme.text)
                    Text("Your rooms, natively on iPhone.")
                        .font(.subheadline)
                        .foregroundStyle(Theme.muted)
                }
                .padding(.top, 40)

                VStack(alignment: .leading, spacing: 14) {
                    field(title: "Server address") {
                        TextField("https://chat.example.com", text: $serverUrl)
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                    }

                    field(title: "Access token") {
                        SecureField("Paste your token", text: $token)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                    }

                    field(title: "Display name (optional)") {
                        TextField("Ada", text: $displayName)
                            .autocorrectionDisabled()
                    }
                }

                Button {
                    Task {
                        await app.signIn(
                            serverUrl: serverUrl,
                            token: token,
                            displayName: displayName
                        )
                    }
                } label: {
                    HStack {
                        Spacer()
                        if app.isWorking {
                            ProgressView().tint(.white)
                        } else {
                            Text("Connect").fontWeight(.semibold)
                        }
                        Spacer()
                    }
                    .padding(.vertical, 14)
                    .background(canSubmit ? Theme.accent : Theme.accentSoft.opacity(0.6))
                    .foregroundStyle(.white)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                }
                .disabled(!canSubmit)
                .buttonStyle(.plain)

                if let startupError = app.startupError {
                    Text(startupError)
                        .font(.footnote)
                        .foregroundStyle(Theme.danger)
                }

                Text("Relay never sends your token anywhere except your own server. Rooms and messages are cached on this device.")
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)
            }
            .padding(.horizontal, 22)
            .frame(maxWidth: 520)
            .frame(maxWidth: .infinity)
        }
        .relayBackground()
        .scrollDismissesKeyboard(.interactively)
    }

    private func field<Content: View>(
        title: String,
        @ViewBuilder content: () -> Content
    ) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title.uppercased())
                .font(.caption2.weight(.semibold))
                .foregroundStyle(Theme.muted)
            content()
                .padding(.horizontal, 14)
                .padding(.vertical, 12)
                .background(Theme.composer, in: RoundedRectangle(cornerRadius: 10))
                .foregroundStyle(Theme.text)
        }
    }
}
