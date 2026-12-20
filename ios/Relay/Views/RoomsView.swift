import SwiftUI

struct RoomsView: View {
    @Binding var tab: AppTab
    @EnvironmentObject private var app: AppState
    @State private var showingCreate = false

    private var rooms: [RoomSummary] {
        app.rooms.filter { !$0.isSpace }
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    if rooms.isEmpty {
                        emptyState
                            .listRowBackground(Color.clear)
                    } else {
                        ForEach(rooms) { room in
                            Button {
                                open(room)
                            } label: {
                                RoomRow(room: room)
                            }
                            .buttonStyle(.plain)
                            .listRowBackground(Theme.sidebar)
                            .listRowInsets(EdgeInsets(top: 6, leading: 10, bottom: 6, trailing: 10))
                        }
                    }
                } header: {
                    Text("Rooms")
                        .foregroundStyle(Theme.muted)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(Theme.sidebar)
            .navigationTitle("Relay")
            .navigationBarTitleDisplayMode(.large)
            .toolbarBackground(Theme.background, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button {
                        showingCreate = true
                    } label: {
                        Image(systemName: "plus.circle.fill")
                            .foregroundStyle(Theme.accent)
                    }
                }
                ToolbarItem(placement: .navigationBarLeading) {
                    Menu {
                        Button("Refresh rooms") { Task { await app.refreshRooms() } }
                        Button("Sign out", role: .destructive) { Task { await app.signOut() } }
                    } label: {
                        AvatarView(
                            name: app.session?.displayName ?? "?",
                            id: app.session?.userId ?? "me",
                            size: 30
                        )
                    }
                }
            }
            .refreshable { await app.refreshRooms() }
            .sheet(isPresented: $showingCreate) {
                CreateRoomView { room in
                    showingCreate = false
                    app.activeRoomId = room.id
                    tab = .chat
                }
            }
        }
    }

    private var emptyState: some View {
        VStack(spacing: 10) {
            Image(systemName: "bubble.left.and.bubble.right")
                .font(.system(size: 40, weight: .light))
                .foregroundStyle(Theme.muted)
            Text("No rooms yet")
                .font(.headline)
                .foregroundStyle(Theme.text)
            Text("Create a room or join one with a code.")
                .font(.subheadline)
                .foregroundStyle(Theme.muted)
            Button("Create a room") { showingCreate = true }
                .buttonStyle(.borderedProminent)
                .tint(Theme.accent)
                .padding(.top, 6)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 40)
    }

    private func open(_ room: RoomSummary) {
        app.activeRoomId = room.id
        tab = .chat
        Task { await app.open(roomId: room.id) }
    }
}

struct RoomRow: View {
    let room: RoomSummary

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: room.isDirect ? "person.fill" : "number")
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(Theme.text)
                .frame(width: 38, height: 38)
                .background(Theme.composer, in: RoundedRectangle(cornerRadius: 12))

            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(room.name)
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    if room.visibility == "private" {
                        Image(systemName: "lock.fill")
                            .font(.system(size: 10))
                            .foregroundStyle(Theme.muted)
                    }
                }
                Text(room.lastMessage ?? room.topic ?? "No messages yet")
                    .font(.system(size: 13))
                    .foregroundStyle(Theme.muted)
                    .lineLimit(1)
            }

            Spacer(minLength: 6)

            if room.unread > 0 {
                Text("\(room.unread)")
                    .font(.system(size: 12, weight: .bold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 3)
                    .background(Theme.accent, in: Capsule())
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
    }
}
