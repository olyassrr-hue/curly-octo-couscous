import SwiftUI

/// First screen. A person needs a name and a password only. The project URL
/// and the publishable key are already filled in.
struct ConnectView: View {
    @EnvironmentObject private var app: AppState

    @State private var projectURL = ""
    @State private var anonKey = ""
    @State private var displayName = ""
    @State private var password = ""
    @State private var showingAdvanced = false

    private var canSubmit: Bool {
        !projectURL.trimmingCharacters(in: .whitespaces).isEmpty
            && anonKey.trimmingCharacters(in: .whitespaces).count > 20
            && displayName.trimmingCharacters(in: .whitespaces).count >= 2
            && password.trimmingCharacters(in: .whitespaces).count >= 6
            && !app.isWorking
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Relay")
                        .font(.system(size: 38, weight: .bold))
                        .foregroundStyle(Theme.text)
                    Text("Chat with your people. No server to run.")
                        .font(.subheadline)
                        .foregroundStyle(Theme.muted)
                }
                .padding(.top, 40)

                VStack(alignment: .leading, spacing: 14) {
                    field(title: "Your name") {
                        TextField("Ada", text: $displayName)
                            .textInputAutocapitalization(.words)
                            .autocorrectionDisabled()
                    }

                    field(title: "Password") {
                        SecureField("At least 6 characters", text: $password)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                    }
                }

                Text("A new name makes a new account. On a new phone, type the same name and password to get your account and your rooms back.")
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)

                Button {
                    Task {
                        await app.connect(
                            projectURL: projectURL,
                            anonKey: anonKey,
                            displayName: displayName,
                            password: password
                        )
                    }
                } label: {
                    HStack {
                        Spacer()
                        if app.isWorking {
                            ProgressView().tint(.white)
                        } else {
                            Text("Start chatting").fontWeight(.semibold)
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

                DisclosureGroup(isExpanded: $showingAdvanced) {
                    VStack(alignment: .leading, spacing: 14) {
                        field(title: "Project URL") {
                            TextField("https://abcd.supabase.co", text: $projectURL)
                                .keyboardType(.URL)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                        }

                        field(title: "API key") {
                            SecureField("Paste the publishable key", text: $anonKey)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                        }
                    }
                    .padding(.top, 10)
                } label: {
                    Text("Supabase project")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Theme.muted)
                }

                Text("The project URL and the API key are already filled in. Change them only for a different Supabase project.")
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)
            }
            .padding(.horizontal, 22)
            .padding(.bottom, 40)
            .frame(maxWidth: 520)
            .frame(maxWidth: .infinity)
        }
        .relayBackground()
        .scrollDismissesKeyboard(.interactively)
        .onAppear {
            if projectURL.isEmpty { projectURL = app.savedProjectURL }
            if anonKey.isEmpty { anonKey = app.savedAnonKey }
            if displayName.isEmpty { displayName = app.savedDisplayName }
        }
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
