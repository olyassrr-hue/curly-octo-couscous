import SwiftUI

struct SearchView: View {
    @State private var query = ""
    @State private var results: [Anime] = []
    @State private var searching = false
    @State private var message: String?

    private let columns = [GridItem(.adaptive(minimum: 110), spacing: 12, alignment: .top)]

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                if searching {
                    ProgressView().tint(Theme.muted).padding(.top, 30)
                }
                if let message {
                    Text(message)
                        .font(.system(size: 14))
                        .foregroundStyle(Theme.muted)
                        .multilineTextAlignment(.center)
                        .padding(24)
                }
                LazyVGrid(columns: columns, spacing: 16) {
                    ForEach(results) { anime in
                        NavigationLink(value: anime) {
                            PosterCard(anime: anime, width: 110)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 16)
            }
            .padding(.vertical, 12)
        }
        .background(Theme.background.ignoresSafeArea())
        .navigationTitle("Search")
        .searchable(text: $query, prompt: "Search anime")
        .navigationDestination(for: Anime.self) { anime in
            DetailView(anime: anime)
        }
        .task(id: query) { await runSearch() }
    }

    private func runSearch() async {
        let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.count < 2 {
            results = []
            message = text.isEmpty ? "Type a title to search." : nil
            searching = false
            return
        }
        // Wait for a pause in typing before asking AniList.
        try? await Task.sleep(nanoseconds: 400_000_000)
        if Task.isCancelled { return }
        searching = true
        message = nil
        do {
            let found = try await AniListClient.search(text)
            if Task.isCancelled { return }
            results = found
            message = found.isEmpty ? "Nothing found for \"\(text)\"." : nil
        } catch is CancellationError {
            return
        } catch {
            if Task.isCancelled { return }
            results = []
            message = error.localizedDescription
        }
        searching = false
    }
}
