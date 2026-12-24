import Foundation

enum AniListError: LocalizedError {
    case network(String)
    case server(String)
    case empty

    var errorDescription: String? {
        switch self {
        case .network(let text): return text
        case .server(let text): return text
        case .empty: return "AniList sent nothing back."
        }
    }
}

/// Small client for AniList's public GraphQL API. No account or key needed.
enum AniListClient {
    private static let endpoint = URL(string: "https://graphql.anilist.co")

    private static let listFields = """
    id
    title { romaji english native }
    coverImage { large extraLarge }
    bannerImage
    averageScore
    episodes
    status
    format
    season
    seasonYear
    genres
    """

    private static func run<T: Decodable>(
        _ query: String,
        _ variables: [String: Any],
        as type: T.Type
    ) async throws -> T {
        guard let url = endpoint else { throw AniListError.network("The AniList address is wrong.") }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 20
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        let body: [String: Any] = ["query": query, "variables": variables]
        request.httpBody = try JSONSerialization.data(withJSONObject: body)

        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await URLSession.shared.data(for: request)
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            throw AniListError.network("Could not reach AniList. Check your connection.")
        }
        if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            if http.statusCode == 429 {
                throw AniListError.server("AniList is busy. Wait a moment and try again.")
            }
            throw AniListError.server("AniList answered with an error (\(http.statusCode)).")
        }
        let decoded: GQLResponse<T>
        do {
            decoded = try JSONDecoder().decode(GQLResponse<T>.self, from: data)
        } catch {
            throw AniListError.server("AniList sent something unexpected.")
        }
        if decoded.data == nil, let first = decoded.errors?.first {
            throw AniListError.server(first.message)
        }
        guard let payload = decoded.data else { throw AniListError.empty }
        return payload
    }

    static func currentSeason(now: Date = Date()) -> (season: String, year: Int) {
        let calendar = Calendar.current
        let month = calendar.component(.month, from: now)
        let year = calendar.component(.year, from: now)
        switch month {
        case 1...3: return ("WINTER", year)
        case 4...6: return ("SPRING", year)
        case 7...9: return ("SUMMER", year)
        default: return ("FALL", year)
        }
    }

    static func list(
        sort: String,
        season: String? = nil,
        year: Int? = nil,
        perPage: Int = 20
    ) async throws -> [Anime] {
        var variables: [String: Any] = ["perPage": perPage, "sort": [sort]]
        if let season { variables["season"] = season }
        if let year { variables["year"] = year }
        let query = """
        query ($perPage: Int, $sort: [MediaSort], $season: MediaSeason, $year: Int) {
          Page(page: 1, perPage: $perPage) {
            media(type: ANIME, sort: $sort, season: $season, seasonYear: $year, isAdult: false) {
              \(listFields)
            }
          }
        }
        """
        let page = try await run(query, variables, as: PageData.self)
        return page.Page?.media ?? []
    }

    static func search(_ text: String, perPage: Int = 30) async throws -> [Anime] {
        let query = """
        query ($search: String, $perPage: Int) {
          Page(page: 1, perPage: $perPage) {
            media(search: $search, type: ANIME, isAdult: false, sort: [SEARCH_MATCH]) {
              \(listFields)
            }
          }
        }
        """
        let page = try await run(query, ["search": text, "perPage": perPage], as: PageData.self)
        return page.Page?.media ?? []
    }

    static func detail(id: Int) async throws -> Anime {
        let query = """
        query ($id: Int) {
          Media(id: $id, type: ANIME) {
            id
            title { romaji english native }
            coverImage { large extraLarge }
            bannerImage
            description(asHtml: false)
            averageScore
            episodes
            duration
            status
            format
            season
            seasonYear
            genres
            studios(isMain: true) { nodes { name } }
            trailer { id site }
            externalLinks { site url type language }
            streamingEpisodes { title thumbnail url site }
            nextAiringEpisode { episode airingAt }
          }
        }
        """
        let media = try await run(query, ["id": id], as: MediaData.self)
        guard let anime = media.Media else { throw AniListError.empty }
        return anime
    }
}
