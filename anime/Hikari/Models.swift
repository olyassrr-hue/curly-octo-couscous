import Foundation

// Shapes of the AniList GraphQL answers. Every field is optional on purpose:
// a missing value must never stop a screen from drawing.

struct AnimeTitle: Codable, Hashable {
    var romaji: String?
    var english: String?
    var native: String?
}

struct CoverImage: Codable, Hashable {
    var large: String?
    var extraLarge: String?
}

struct StudioNode: Codable, Hashable {
    var name: String?
}

struct StudioConnection: Codable, Hashable {
    var nodes: [StudioNode]?
}

struct Trailer: Codable, Hashable {
    var id: String?
    var site: String?
}

struct ExternalLink: Codable, Hashable {
    var site: String?
    var url: String?
    var type: String?
    var language: String?
}

struct StreamingEpisode: Codable, Hashable {
    var title: String?
    var thumbnail: String?
    var url: String?
    var site: String?
}

struct NextAiring: Codable, Hashable {
    var episode: Int?
    var airingAt: Int?
}

struct Anime: Codable, Identifiable, Hashable {
    let id: Int
    var title: AnimeTitle?
    var coverImage: CoverImage?
    var bannerImage: String?
    var averageScore: Int?
    var episodes: Int?
    var duration: Int?
    var status: String?
    var format: String?
    var season: String?
    var seasonYear: Int?
    var genres: [String]?
    var description: String?
    var studios: StudioConnection?
    var trailer: Trailer?
    var externalLinks: [ExternalLink]?
    var streamingEpisodes: [StreamingEpisode]?
    var nextAiringEpisode: NextAiring?

    var displayTitle: String {
        for candidate in [title?.english, title?.romaji, title?.native] {
            if let text = candidate?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty {
                return text
            }
        }
        return "Untitled"
    }

    var posterURL: String? { coverImage?.extraLarge ?? coverImage?.large }

    var scoreText: String? {
        guard let score = averageScore, score > 0 else { return nil }
        return String(format: "%.1f", Double(score) / 10.0)
    }

    var statusText: String? {
        guard let status else { return nil }
        switch status {
        case "FINISHED": return "Finished"
        case "RELEASING": return "Airing"
        case "NOT_YET_RELEASED": return "Not yet released"
        case "CANCELLED": return "Cancelled"
        case "HIATUS": return "On hiatus"
        default: return status.capitalized
        }
    }

    var formatText: String? {
        guard let format, !format.isEmpty else { return nil }
        return format.replacingOccurrences(of: "_", with: " ")
    }

    /// The description without AniList's HTML tags.
    var plainDescription: String {
        guard var text = description, !text.isEmpty else { return "" }
        text = text.replacingOccurrences(of: "<br>", with: "\n")
        text = text.replacingOccurrences(of: "<br/>", with: "\n")
        text = text.replacingOccurrences(of: "<br />", with: "\n")
        text = text.replacingOccurrences(of: "<[^>]+>", with: "", options: .regularExpression)
        let entities = ["&amp;": "&", "&quot;": "\"", "&#039;": "'", "&lt;": "<", "&gt;": ">", "&nbsp;": " "]
        for (entity, value) in entities {
            text = text.replacingOccurrences(of: entity, with: value)
        }
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Official streaming services AniList knows about for this show.
    var streamingLinks: [ExternalLink] {
        (externalLinks ?? []).filter {
            ($0.type ?? "").uppercased() == "STREAMING" && URL(string: $0.url ?? "") != nil
        }
    }
}

struct GQLError: Decodable {
    let message: String
}

struct GQLResponse<T: Decodable>: Decodable {
    let data: T?
    let errors: [GQLError]?
}

struct PageData: Decodable {
    let Page: PageBody?
}

struct PageBody: Decodable {
    let media: [Anime]?
}

struct MediaData: Decodable {
    let Media: Anime?
}
