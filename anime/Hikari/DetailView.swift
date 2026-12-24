import SwiftUI

struct DetailView: View {
    let anime: Anime

    @State private var full: Anime?
    @State private var loadFailed = false
    @State private var showingTrailer = false

    private var shown: Anime { full ?? anime }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header
                facts
                if !shown.plainDescription.isEmpty {
                    Text(shown.plainDescription)
                        .font(.system(size: 14))
                        .foregroundStyle(.white.opacity(0.85))
                        .fixedSize(horizontal: false, vertical: true)
                }
                trailerButton
                watchSection
                if full == nil && !loadFailed {
                    ProgressView().tint(Theme.muted).frame(maxWidth: .infinity)
                }
                if loadFailed {
                    ErrorCard(message: "Could not load the details.") {
                        Task { await load() }
                    }
                }
            }
            .padding(16)
        }
        .background(Theme.background.ignoresSafeArea())
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .sheet(isPresented: $showingTrailer) {
            if let id = shown.trailer?.id {
                TrailerSheet(title: shown.displayTitle, videoID: id)
            }
        }
    }

    // MARK: - Pieces

    private var header: some View {
        HStack(alignment: .bottom, spacing: 14) {
            PosterImage(urlString: shown.posterURL)
                .frame(width: 110, height: 160)
                .clipShape(RoundedRectangle(cornerRadius: 12))
            VStack(alignment: .leading, spacing: 6) {
                Text(shown.displayTitle)
                    .font(.system(size: 22, weight: .bold))
                    .foregroundStyle(.white)
                    .fixedSize(horizontal: false, vertical: true)
                if let studio = shown.studios?.nodes?.first?.name {
                    Text(studio)
                        .font(.system(size: 13))
                        .foregroundStyle(Theme.muted)
                }
                if let score = shown.scoreText {
                    Label(score, systemImage: "star.fill")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(Theme.accent)
                }
            }
            Spacer(minLength: 0)
        }
    }

    private var facts: some View {
        var items: [String] = []
        if let text = shown.formatText { items.append(text) }
        if let text = shown.statusText { items.append(text) }
        if let count = shown.episodes { items.append("\(count) episodes") }
        if let minutes = shown.duration { items.append("\(minutes) min") }
        if let season = shown.season, let year = shown.seasonYear {
            items.append("\(season.capitalized) \(year)")
        }
        return VStack(alignment: .leading, spacing: 8) {
            if !items.isEmpty {
                Text(items.joined(separator: " · "))
                    .font(.system(size: 13))
                    .foregroundStyle(Theme.muted)
            }
            if let genres = shown.genres, !genres.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(genres, id: \.self) { genre in
                            Text(genre)
                                .font(.system(size: 12))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 5)
                                .background(Theme.card, in: Capsule())
                        }
                    }
                }
            }
            if let next = shown.nextAiringEpisode, let episode = next.episode, let time = next.airingAt {
                let date = Date(timeIntervalSince1970: TimeInterval(time))
                Text("Episode \(episode) airs \(date.formatted(date: .abbreviated, time: .shortened))")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Theme.accent)
            }
        }
    }

    @ViewBuilder
    private var trailerButton: some View {
        if let trailer = shown.trailer, (trailer.site ?? "").lowercased() == "youtube",
           let id = trailer.id, !id.isEmpty {
            Button {
                showingTrailer = true
            } label: {
                Label("Play trailer", systemImage: "play.fill")
                    .font(.system(size: 15, weight: .semibold))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 12)
            }
            .buttonStyle(.borderedProminent)
            .tint(Theme.accent)
        }
    }

    @ViewBuilder
    private var watchSection: some View {
        let episodes = (shown.streamingEpisodes ?? []).filter { URL(string: $0.url ?? "") != nil }
        let services = shown.streamingLinks
        VStack(alignment: .leading, spacing: 12) {
            Text("Where to watch")
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(.white)

            if !services.isEmpty {
                ForEach(services, id: \.self) { link in
                    if let url = URL(string: link.url ?? "") {
                        Link(destination: url) {
                            linkRow(title: link.site ?? "Streaming site", detail: "Open the official page")
                        }
                    }
                }
            }

            if !episodes.isEmpty {
                Text("Episodes")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Theme.muted)
                    .padding(.top, 4)
                ForEach(Array(episodes.prefix(60).enumerated()), id: \.offset) { _, episode in
                    if let url = URL(string: episode.url ?? "") {
                        Link(destination: url) {
                            HStack(spacing: 10) {
                                PosterImage(urlString: episode.thumbnail)
                                    .frame(width: 96, height: 54)
                                    .clipShape(RoundedRectangle(cornerRadius: 8))
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(episode.title ?? "Episode")
                                        .font(.system(size: 13, weight: .semibold))
                                        .foregroundStyle(.white)
                                        .lineLimit(2)
                                        .multilineTextAlignment(.leading)
                                    Text(episode.site ?? "")
                                        .font(.system(size: 11))
                                        .foregroundStyle(Theme.muted)
                                }
                                Spacer(minLength: 0)
                                Image(systemName: "arrow.up.right.square")
                                    .foregroundStyle(Theme.muted)
                            }
                            .padding(8)
                            .background(Theme.card, in: RoundedRectangle(cornerRadius: 12))
                        }
                    }
                }
            }

            if services.isEmpty && episodes.isEmpty && (full != nil || loadFailed) {
                Text("AniList has no official streaming links for this title yet. Try a search:")
                    .font(.system(size: 13))
                    .foregroundStyle(Theme.muted)
            }
            if full != nil || loadFailed {
                searchLinks
            }

            Text("Hikari does not host any video. Episodes open on the official service or app.")
                .font(.system(size: 11))
                .foregroundStyle(Theme.muted)
        }
    }

    @ViewBuilder
    private var searchLinks: some View {
        let encoded = shown.displayTitle.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? ""
        if let justWatch = URL(string: "https://www.justwatch.com/us/search?q=\(encoded)") {
            Link(destination: justWatch) {
                linkRow(title: "Find it on JustWatch", detail: "Shows which services carry it")
            }
        }
        if let crunchyroll = URL(string: "https://www.crunchyroll.com/search?q=\(encoded)") {
            Link(destination: crunchyroll) {
                linkRow(title: "Search Crunchyroll", detail: "Official anime streaming")
            }
        }
    }

    private func linkRow(title: String, detail: String) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(.white)
                Text(detail)
                    .font(.system(size: 12))
                    .foregroundStyle(Theme.muted)
            }
            Spacer(minLength: 0)
            Image(systemName: "arrow.up.right.square")
                .foregroundStyle(Theme.accent)
        }
        .padding(12)
        .background(Theme.card, in: RoundedRectangle(cornerRadius: 12))
    }

    // MARK: - Loading

    private func load() async {
        loadFailed = false
        do {
            let loaded = try await AniListClient.detail(id: anime.id)
            if Task.isCancelled { return }
            full = loaded
        } catch is CancellationError {
            return
        } catch {
            if Task.isCancelled { return }
            loadFailed = true
        }
    }
}
