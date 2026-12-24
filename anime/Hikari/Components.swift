import SwiftUI

/// A picture from a link, with a calm placeholder when it is missing or fails.
struct PosterImage: View {
    let urlString: String?

    private var placeholder: some View {
        ZStack {
            Theme.card
            Image(systemName: "photo")
                .foregroundStyle(Theme.muted)
        }
    }

    var body: some View {
        if let urlString, let url = URL(string: urlString) {
            AsyncImage(url: url) { phase in
                switch phase {
                case .success(let image):
                    image
                        .resizable()
                        .scaledToFill()
                case .failure:
                    placeholder
                case .empty:
                    ZStack {
                        Theme.card
                        ProgressView().tint(Theme.muted)
                    }
                @unknown default:
                    placeholder
                }
            }
        } else {
            placeholder
        }
    }
}

struct PosterCard: View {
    let anime: Anime
    var width: CGFloat = 130

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ZStack(alignment: .topTrailing) {
                PosterImage(urlString: anime.posterURL)
                    .frame(width: width, height: width * 1.45)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                if let score = anime.scoreText {
                    Text(score)
                        .font(.system(size: 11, weight: .bold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 3)
                        .background(Theme.accent, in: Capsule())
                        .padding(6)
                }
            }
            Text(anime.displayTitle)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.white)
                .lineLimit(2)
                .multilineTextAlignment(.leading)
                .frame(width: width, alignment: .leading)
        }
    }
}

struct ErrorCard: View {
    let message: String
    let retry: () -> Void

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle")
                .font(.system(size: 22))
            Text(message)
                .font(.system(size: 14))
                .multilineTextAlignment(.center)
            Button("Try again", action: retry)
                .buttonStyle(.borderedProminent)
                .tint(Theme.accent)
        }
        .foregroundStyle(Theme.muted)
        .padding(24)
        .frame(maxWidth: .infinity)
    }
}
