import SwiftUI

enum AppTab: Hashable {
    case spaces
    case rooms
    case chat
    case people
}

struct RootView: View {
    @EnvironmentObject private var app: AppState
    @State private var tab: AppTab = .rooms

    private var errorBinding: Binding<Bool> {
        Binding(
            get: { app.errorMessage != nil },
            set: { presented in
                if !presented { app.errorMessage = nil }
            }
        )
    }

    var body: some View {
        Group {
            if app.session == nil {
                ConnectView()
            } else {
                tabs
            }
        }
        .relayBackground()
        .task { await app.start() }
        .alert("Something went wrong", isPresented: errorBinding) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(app.errorMessage ?? "")
        }
    }

    private var tabs: some View {
        TabView(selection: $tab) {
            SpacesView(tab: $tab)
                .tabItem { Label("Spaces", systemImage: "square.grid.2x2.fill") }
                .tag(AppTab.spaces)

            RoomsView(tab: $tab)
                .tabItem { Label("Rooms", systemImage: "bubble.left.and.bubble.right.fill") }
                .tag(AppTab.rooms)

            ChatTabView(tab: $tab)
                .tabItem { Label("Chat", systemImage: "text.bubble.fill") }
                .tag(AppTab.chat)

            PeopleView()
                .tabItem { Label("People", systemImage: "person.2.fill") }
                .tag(AppTab.people)
        }
        .tint(Theme.accent)
    }
}

struct ChatTabView: View {
    @Binding var tab: AppTab
    @EnvironmentObject private var app: AppState

    var body: some View {
        NavigationStack {
            if let room = app.room(id: app.activeRoomId) {
                ChatView(room: room)
            } else {
                VStack(spacing: 14) {
                    Image(systemName: "text.bubble")
                        .font(.system(size: 42, weight: .light))
                        .foregroundStyle(Theme.muted)
                    Text("Pick a room")
                        .font(.title3.weight(.semibold))
                        .foregroundStyle(Theme.text)
                    Text("Open the Rooms tab and choose a conversation.")
                        .font(.subheadline)
                        .foregroundStyle(Theme.muted)
                    Button("Browse rooms") { tab = .rooms }
                        .buttonStyle(.borderedProminent)
                        .tint(Theme.accent)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Theme.chat)
                .toolbar(.hidden, for: .navigationBar)
            }
        }
    }
}
