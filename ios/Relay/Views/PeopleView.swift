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
                            online: true,
                            isOwn: true
                        )
                        .listRowBackground(Theme.sidebar)
                    }
                }

                Section {
                    if members.isEmpty {
                        Text(app.activeRoomId == nil
                             ? "Open a room to see its members."
                             : "No members are cached yet. Pull to refresh.")
                            .font(.subheadline)
                            .foregroundStyle(Theme.muted)
                            .listRowBackground(Color.clear)
                    } else {
                        ForEach(members) { member in
                            MemberRow(
                                name: member.displayName,
                                id: member.userId,
                                online: member.isOnline,
                                isOwn: member.isOwn
                            )
                            .listRowBackground(Theme.sidebar)
                        }
                    }
                } header: {
                    Text(app.room(id: app.activeRoomId)?.name ?? "Room")
                        .foregroundStyle(Theme.muted)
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
    let online: Bool
    let isOwn: Bool

    var body: some View {
        HStack(spacing: 12) {
            ZStack(alignment: .bottomTrailing) {
                AvatarView(name: name, id: id, size: 38)
                Circle()
                    .fill(online ? Theme.success : Theme.muted)
                    .frame(width: 10, height: 10)
                    .overlay(Circle().stroke(Theme.sidebar, lineWidth: 2))
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(name)
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(Theme.text)
                Text(isOwn ? "you" : (online ? "online" : "offline"))
                    .font(.system(size: 12))
                    .foregroundStyle(Theme.muted)
            }
            Spacer()
        }
        .padding(.vertical, 2)
    }
}
