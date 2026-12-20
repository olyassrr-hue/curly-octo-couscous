import AuthenticationServices
import SwiftUI

/// First screen. A person signs in with an email address and a password, or
/// with Apple. The project URL and the publishable key are already filled in.
struct ConnectView: View {
    @EnvironmentObject private var app: AppState

    @State private var projectURL = ""
    @State private var anonKey = ""
    @State private var email = ""
    @State private var password = ""
    @State private var nonce = ""
    @State private var showingAdvanced = false

    private var canSubmit: Bool {
        !projectURL.trimmingCharacters(in: .whitespaces).isEmpty
            && anonKey.trimmingCharacters(in: .whitespaces).count > 20
            && email.contains("@")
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
                    field(title: "Email") {
                        TextField("ada@example.com", text: $email)
                            .keyboardType(.emailAddress)
                            .textContentType(.emailAddress)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                    }

                    field(title: "Password") {
                        SecureField("At least 6 characters", text: $password)
                            .textContentType(.password)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                    }
                }

                Button {
                    Task {
                        await app.connect(
                            projectURL: projectURL,
                            anonKey: anonKey,
                            email: email,
                            password: password
                        )
                    }
                } label: {
                    HStack {
                        Spacer()
                        if app.isWorking {
                            ProgressView().tint(.white)
                        } else {
                            Text("Continue with email").fontWeight(.semibold)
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

                HStack(spacing: 12) {
                    Rectangle()
                        .fill(Theme.muted.opacity(0.25))
                        .frame(height: 1)
                    Text("or")
                        .font(.footnote)
                        .foregroundStyle(Theme.muted)
                    Rectangle()
                        .fill(Theme.muted.opacity(0.25))
                        .frame(height: 1)
                }

                SignInWithAppleButton(.signIn) { request in
                    let fresh = AppleSignIn.randomNonce()
                    nonce = fresh
                    request.requestedScopes = [.fullName, .email]
                    request.nonce = AppleSignIn.sha256(fresh)
                } onCompletion: { result in
                    handleApple(result)
                }
                .signInWithAppleButtonStyle(.white)
                .frame(height: 50)
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .disabled(app.isWorking)

                Text("A new email makes a new account. Supabase mails you a link first. On a new phone, use the same email and password to get your rooms back.")
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)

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

                Text("The project URL and the API key are already filled in. Change them only for a different Supabase project. Apple sign-in needs the Apple provider turned on in Supabase.")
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
            if email.isEmpty { email = app.savedEmail }
        }
    }

    /// Apple hands back an identity token. The core swaps it for a Supabase
    /// session, so this device keeps no password.
    private func handleApple(_ result: Result<ASAuthorization, Error>) {
        switch result {
        case .success(let authorization):
            guard
                let credential = authorization.credential as? ASAuthorizationAppleIDCredential,
                let data = credential.identityToken,
                let token = String(data: data, encoding: .utf8)
            else {
                app.errorMessage = "Apple did not send a sign-in token. Try again."
                return
            }
            let shared = [credential.fullName?.givenName, credential.fullName?.familyName]
                .compactMap { $0 }
                .joined(separator: " ")
            let name = shared.isEmpty
                ? AppleSignIn.name(from: AppleSignIn.email(in: token))
                : shared
            Task {
                await app.connectWithApple(
                    projectURL: projectURL,
                    anonKey: anonKey,
                    idToken: token,
                    nonce: nonce,
                    displayName: name
                )
            }
        case .failure(let error):
            app.errorMessage = error.localizedDescription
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
