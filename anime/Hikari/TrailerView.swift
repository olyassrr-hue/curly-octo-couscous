import SwiftUI
import WebKit

/// Plays a YouTube trailer inside the app.
struct YouTubePlayer: UIViewRepresentable {
    let videoID: String

    /// Video ids are letters, digits, "-" and "_". Anything else is dropped.
    private var safeID: String {
        String(videoID.filter { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" })
    }

    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.allowsInlineMediaPlayback = true
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.isOpaque = false
        view.backgroundColor = .black
        view.scrollView.isScrollEnabled = false
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {
        let id = safeID
        guard !id.isEmpty else { return }
        if context.coordinator.loadedID == id { return }
        context.coordinator.loadedID = id
        let html = """
        <html><head><meta name="viewport" content="width=device-width, initial-scale=1">
        <style>html,body{margin:0;height:100%;background:#000}iframe{border:0;width:100%;height:100%}</style>
        </head><body>
        <iframe src="https://www.youtube.com/embed/\(id)?playsinline=1&rel=0"
                allow="autoplay; encrypted-media; picture-in-picture" allowfullscreen></iframe>
        </body></html>
        """
        view.loadHTMLString(html, baseURL: URL(string: "https://www.youtube.com"))
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    final class Coordinator {
        var loadedID = ""
    }
}

struct TrailerSheet: View {
    let title: String
    let videoID: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            YouTubePlayer(videoID: videoID)
                .background(Color.black)
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { dismiss() }
                    }
                    ToolbarItem(placement: .bottomBar) {
                        if let url = URL(string: "https://www.youtube.com/watch?v=\(videoID)") {
                            Link("Open in YouTube", destination: url)
                        }
                    }
                }
        }
        .preferredColorScheme(.dark)
    }
}
