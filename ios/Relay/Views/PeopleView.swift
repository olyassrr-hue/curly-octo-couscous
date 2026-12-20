import SwiftUI

struct PeopleView: View {
    @EnvironmentObject private var app: AppState

    private var members: [MemberSummary] {
        guard let roomId = app.activeRoomId else { return [] }
        return app.roomMembers(roomId)
    }

    var body: some View {
        NavigationStack {
            List {
                if let session = app.session {
                    Section("You") {
                        MemberRow(
                            name: session.displayName,
                            id: session.userId,
                            isOwn: true
                        )
                        .listRowBackground(Theme.sidebar)
                    }
                }

                Section {
                    if members.isEmpty {
                        Text(app.activeRoomId == nil
                             ? "Open a room to see its members."
                             : "No members yet.")
                            .font(.subheadline)
                            .foregroundStyle(Theme.muted)
                            .listRowBackground(Color.clear)
                    } else {
                        ForEach(members) { member in
                            MemberRow(
                                name: member.displayName,
                                id: member.userId,
                                isOwn: member.isOwn
                            )
                            .listRowBackground(Theme.sidebar)
                        }
                    }
                } header: {
                    Text(app.room(id: app.activeRoomId)?.name ?? "Room")
                        .foregroundStyle(Theme.muted)
                }

                if let room = app.room(id: app.activeRoomId) {
                    Section {
                        Text(room.inviteCode)
                            .font(.system(size: 16, weight: .semibold, design: .monospaced))
                            .foregroundStyle(Theme.text)
                        Text("Share this code so someone can join #\(room.name).")
                            .font(.footnote)
                            .foregroundStyle(Theme.muted)
                    } header: {
                        Text("Invite code").foregroundStyle(Theme.muted)
                    }
                    .listRowBackground(Theme.sidebar)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(Theme.sidebar)
            .navigationTitle("People")
            .toolbar {
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button("Sign out", role: .destructive) {
                        Task { await app.signOut() }
                    }
                    .font(.footnote)
                }
            }
        }
    }
}

struct MemberRow: View {
    let name: String
    let id: String
    let isOwn: Bool

    var body: some View {
        HStack(spacing: 12) {
            AvatarView(name: name, id: id, size: 38)
            VStack(alignment: .leading, spacing: 2) {
                Text(name)
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(Theme.text)
                Text(isOwn ? "you" : "member")
                    .font(.system(size: 12))
                    .foregroundStyle(Theme.muted)
            }
            Spacer()
        }
        .padding(.vertical, 2)
    }
}
