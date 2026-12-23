import SwiftUI

@main
struct GeoshiftApp: App {
    @StateObject private var model = Model()

    var body: some Scene {
        WindowGroup {
            PanelView(model: model)
                .ignoresSafeArea()
                .fullScreenCover(item: $model.site) { SiteView(site: $0) }
        }
    }
}

final class Model: ObservableObject {
    @Published var site: Site?
}

/// A page opened with a chosen place. / Страница, открытая с выбранным местом.
struct Site: Identifiable {
    let id = UUID()
    let url: URL
    let script: String
    /// The language chosen in the panel. / Язык, выбранный в панели.
    let ru: Bool

    /// Accepts a message from the panel. / Разбирает сообщение панели.
    init?(message: [String: Any]) {
        guard message["cmd"] as? String == "open", let text = message["url"] as? String, let url = URL(string: text),
              ["http", "https"].contains(url.scheme?.lowercased() ?? ""),
              let lat = message["lat"] as? Double, let lon = message["lon"] as? Double,
              (-90...90).contains(lat), (-180...180).contains(lon) else { return nil }
        let config: [String: Any] = [
            "lat": lat, "lon": lon, "line": message["line"] as? [[Double]] ?? [], "offset": message["offset"] as? Double ?? 0,
            "speed": message["speed"] as? Double ?? 0, "accuracy": message["accuracy"] as? Double ?? 15,
            "start": Date().timeIntervalSince1970 * 1000,
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: config), let json = String(data: data, encoding: .utf8) else { return nil }
        self.url = url
        ru = message["lang"] as? String == "ru"
        script = "(() => {" + Resource.text("engine.js") + "\n" + Resource.text("browser.js").replacingOccurrences(of: "/*CONFIG*/", with: json) + "})();"
    }
}

enum Resource {
    static func text(_ name: String) -> String {
        guard let url = Bundle.main.url(forResource: name, withExtension: nil), let text = try? String(contentsOf: url, encoding: .utf8) else {
            fatalError("missing resource \(name)")
        }
        return text
    }
}
