import SwiftUI

struct SpacesView: View {
    @Binding var tab: AppTab
    @EnvironmentObject private var app: AppState

    private var spaces: [RoomSummary] {
        app.rooms.filter(\.isSpace)
    }

    private var rooms: [RoomSummary] {
        app.rooms.filter { !$0.isSpace }
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    if spaces.isEmpty {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("No spaces yet")
                                .font(.headline)
                                .foregroundStyle(Theme.text)
                            Text("A space groups rooms. Create one from the Rooms tab.")
                                .font(.subheadline)
                                .foregroundStyle(Theme.muted)
                        }
                        .padding(.vertical, 8)
                        .listRowBackground(Color.clear)
                    } else {
                        ForEach(spaces) { space in
                            Button {
                                tab = .rooms
                            } label: {
                                HStack(spacing: 12) {
                                    Image(systemName: "square.grid.2x2.fill")
                                        .foregroundStyle(Theme.accent)
                                        .frame(width: 38, height: 38)
                                        .background(Theme.composer, in: RoundedRectangle(cornerRadius: 12))
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(space.name)
                                            .font(.system(size: 16, weight: .semibold))
                                            .foregroundStyle(Theme.text)
                                        Text(space.topic ?? "Space")
                                            .font(.system(size: 12))
                                            .foregroundStyle(Theme.muted)
                                            .lineLimit(1)
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right")
                                        .font(.system(size: 12, weight: .semibold))
                                        .foregroundStyle(Theme.muted)
                                }
                                .padding(.vertical, 4)
                            }
                            .buttonStyle(.plain)
                            .listRowBackground(Theme.sidebar)
                        }
                    }
                } header: {
                    Text("Spaces").foregroundStyle(Theme.muted)
                }

                Section {
                    ForEach(rooms) { room in
                        Button {
                            app.activeRoomId = room.id
                            tab = .chat
                            Task { await app.open(roomId: room.id) }
                        } label: {
                            HStack(spacing: 10) {
                                Image(systemName: room.isDirect ? "person.fill" : "number")
                                    .foregroundStyle(Theme.muted)
                                Text(room.name)
                                    .foregroundStyle(Theme.text)
                                Spacer()
                            }
                            .padding(.vertical, 2)
                        }
                        .buttonStyle(.plain)
                        .listRowBackground(Theme.sidebar)
                    }
                } header: {
                    Text("All rooms").foregroundStyle(Theme.muted)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(Theme.sidebar)
            .navigationTitle("Spaces")
        }
    }
}
