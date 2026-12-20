import SwiftUI

struct CreateRoomView: View {
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var app: AppState

    let onCreated: (RoomSummary) -> Void

    @State private var name = ""
    @State private var topic = ""
    @State private var isPublic = false
    @State private var inviteCode = ""
    @State private var joinCode = ""
    @State private var error: String?
    @State private var isWorking = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Room name", text: $name)
                    TextField("Topic (optional)", text: $topic)
                    Picker("Visibility", selection: $isPublic) {
                        Text("Private").tag(false)
                        Text("Public").tag(true)
                    }
                    .pickerStyle(.segmented)
                    TextField("Invite code (optional)", text: $inviteCode)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                } header: {
                    Text("Create a room")
                } footer: {
                    Text(isPublic
                         ? "Anyone with the server address can find this room."
                         : "Only people with the invite code can join.")
                        .foregroundStyle(Theme.muted)
                }

                Section {
                    Button {
                        Task { await create() }
                    } label: {
                        HStack {
                            Text("Create room").fontWeight(.semibold)
                            Spacer()
                            if isWorking { ProgressView() }
                        }
                    }
                    .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty || isWorking)
                    .foregroundStyle(Theme.accent)
                }

                Section {
                    TextField("Join code", text: $joinCode)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    Button {
                        Task { await join() }
                    } label: {
                        Text("Join with code").fontWeight(.semibold)
                    }
                    .disabled(joinCode.trimmingCharacters(in: .whitespaces).isEmpty || isWorking)
                    .foregroundStyle(Theme.accent)
                } header: {
                    Text("Join an existing room")
                }

                if let error {
                    Section {
                        Text(error)
                            .font(.footnote)
                            .foregroundStyle(Theme.danger)
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.sidebar)
            .navigationTitle("New room")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private func create() async {
        isWorking = true
        error = nil
        defer { isWorking = false }
        do {
            let room = try await app.createRoom(
                name: name.trimmingCharacters(in: .whitespaces),
                topic: topic.trimmingCharacters(in: .whitespaces),
                isPublic: isPublic,
                inviteCode: inviteCode.trimmingCharacters(in: .whitespaces)
            )
            onCreated(room)
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func join() async {
        isWorking = true
        error = nil
        defer { isWorking = false }
        do {
            try await app.joinRoom(code: joinCode.trimmingCharacters(in: .whitespaces))
            if let room = app.room(id: app.activeRoomId) {
                onCreated(room)
            }
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }
}
