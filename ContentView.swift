import SwiftUI

struct TimingsResponse: Decodable {
    struct DataBox: Decodable { let timings: [String: String] }
    let data: DataBox
}

struct ContentView: View {
    @State private var city = "Casablanca"
    @State private var country = "Morocco"
    @State private var times: [(String, String)] = []
    @State private var error: String?
    @State private var loading = false

    private let order = ["Fajr", "Sunrise", "Dhuhr", "Asr", "Maghrib", "Isha"]

    var body: some View {
        NavigationView {
            Form {
                Section("Location") {
                    TextField("City", text: $city)
                    TextField("Country", text: $country)
                    Button("Get prayer times") { Task { await load() } }
                }

                Section("Today") {
                    if loading {
                        ProgressView()
                    } else if let error {
                        Text(error).foregroundColor(.red)
                    } else {
                        ForEach(times, id: \.0) { name, time in
                            HStack {
                                Text(name)
                                Spacer()
                                Text(time).monospacedDigit()
                            }
                        }
                    }
                }
            }
            .navigationTitle("Salat")
        }
        .task { await load() }
    }

    func load() async {
        loading = true
        error = nil
        defer { loading = false }

        var comps = URLComponents(string: "https://api.aladhan.com/v1/timingsByCity")!
        comps.queryItems = [
            URLQueryItem(name: "city", value: city),
            URLQueryItem(name: "country", value: country),
            URLQueryItem(name: "method", value: "3")
        ]

        do {
            let (data, _) = try await URLSession.shared.data(from: comps.url!)
            let decoded = try JSONDecoder().decode(TimingsResponse.self, from: data)
            times = order.compactMap { key in
                decoded.data.timings[key].map { (key, $0) }
            }
        } catch {
            self.error = "Couldn't load times. Check city/country and internet."
        }
    }
}
