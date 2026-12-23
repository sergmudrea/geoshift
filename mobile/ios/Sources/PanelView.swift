import SwiftUI
import WebKit

/// The panel shared with Android. / Панель, общая с Android.
struct PanelView: UIViewRepresentable {
    let model: Model

    func makeCoordinator() -> Bridge { Bridge(model: model) }

    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.userContentController.add(context.coordinator, name: "geoshift")
        let web = WKWebView(frame: .zero, configuration: configuration)
        web.navigationDelegate = context.coordinator
        web.scrollView.isScrollEnabled = false
        web.scrollView.contentInsetAdjustmentBehavior = .never
        // The address identifies the app to the map server. / Адрес представляет приложение серверу карт.
        web.loadHTMLString(Self.page(), baseURL: URL(string: "https://sergmudrea.github.io/geoshift/"))
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {}

    static func page() -> String {
        var html = Resource.text("index.html")
        for css in ["leaflet.css", "style.css"] {
            html = html.replacingOccurrences(of: "<link rel=\"stylesheet\" href=\"\(css)\">", with: "<style>\(Resource.text(css))</style>")
        }
        for js in ["leaflet.js", "app.js"] {
            html = html.replacingOccurrences(of: "<script src=\"\(js)\"></script>", with: "<script>\(Resource.text(js))</script>")
        }
        return html
    }

    final class Bridge: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
        let model: Model
        init(model: Model) { self.model = model }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            if message.frameInfo.isMainFrame, let body = message.body as? [String: Any], let site = Site(message: body) {
                model.site = site
            }
        }

        // Links from the panel open in Safari. / Ссылки из панели открывает Safari.
        func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            guard action.navigationType == .linkActivated, let url = action.request.url else { return decisionHandler(.allow) }
            UIApplication.shared.open(url)
            decisionHandler(.cancel)
        }
    }
}
