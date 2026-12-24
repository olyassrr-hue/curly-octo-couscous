import SwiftUI

@MainActor
final class DiscoverModel: ObservableObject {
    struct Row: Identifiable {
        let id: String
        let title: String
        var items: [Anime] = []
        var failed = false
    }

    @Published var rows: [Row] = []
    @Published var loading = false
    @Published var message: String?

    func load(force: Bool = false) async {
        if loading { return }
        if !force, rows.contains(where: { !$0.items.isEmpty }) { return }
        loading = true
        message = nil
        defer { loading = false }

        let now = AniListClient.currentSeason()
        async let trending = Self.fetch { try await AniListClient.list(sort: "TRENDING_DESC") }
        async let seasonal = Self.fetch {
            try await AniListClient.list(sort: "POPULARITY_DESC", season: now.season, year: now.year)
        }
        async let top = Self.fetch { try await AniListClient.list(sort: "SCORE_DESC") }
        let results = await [trending, seasonal, top]
        let titles = ["Trending now", "Popular this season", "Top rated"]
        let ids = ["trending", "seasonal", "top"]

        var built: [Row] = []
        for index in 0..<results.count {
            built.append(Row(
                id: ids[index],
                title: titles[index],
                items: results[index] ?? [],
                failed: results[index] == nil
            ))
        }
        rows = built
        if built.allSatisfy({ $0.failed }) {
            message = "Could not load anime. Check your connection and try again."
        }
    }

    nonisolated private static func fetch(_ work: () async throws -> [Anime]) async -> [Anime]? {
        do {
            return try await work()
        } catch {
            return nil
        }
    }
}

struct DiscoverView: View {
    @StateObject private var model = DiscoverModel()

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 22) {
                if let message = model.message {
                    ErrorCard(message: message) {
                        Task { await model.load(force: true) }
                    }
                } else if model.rows.isEmpty {
                    ProgressView()
                        .tint(Theme.muted)
                        .frame(maxWidth: .infinity)
                        .padding(.top, 80)
                }
                ForEach(model.rows) { row in
                    if !row.items.isEmpty {
                        VStack(alignment: .leading, spacing: 10) {
                            Text(row.title)
                                .font(.system(size: 20, weight: .bold))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 16)
                            ScrollView(.horizontal, showsIndicators: false) {
                                LazyHStack(alignment: .top, spacing: 12) {
                                    ForEach(row.items) { anime in
                                        NavigationLink(value: anime) {
                                            PosterCard(anime: anime)
                                        }
                                        .buttonStyle(.plain)
                                    }
                                }
                                .padding(.horizontal, 16)
                            }
                        }
                    } else if row.failed {
                        Text("\(row.title) could not load.")
                            .font(.system(size: 13))
                            .foregroundStyle(Theme.muted)
                            .padding(.horizontal, 16)
                    }
                }
            }
            .padding(.vertical, 12)
        }
        .background(Theme.background.ignoresSafeArea())
        .navigationTitle("Hikari")
        .navigationDestination(for: Anime.self) { anime in
            DetailView(anime: anime)
        }
        .task { await model.load() }
        .refreshable { await model.load(force: true) }
    }
}
