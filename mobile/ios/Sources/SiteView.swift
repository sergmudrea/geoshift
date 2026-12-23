import SwiftUI
import WebKit

struct SiteView: View {
    let site: Site
    @Environment(\.dismiss) private var dismiss
    @StateObject private var page = Page()

    private var ru: Bool { Locale.preferredLanguages.first?.hasPrefix("ru") == true }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 20) {
                Button(ru ? "Готово" : "Done") { dismiss() }
                Text(page.title).lineLimit(1).frame(maxWidth: .infinity)
                Button { page.web?.goBack() } label: { Image(systemName: "chevron.left") }
                    .disabled(!page.canGoBack).accessibilityLabel(ru ? "Назад" : "Back")
                Button { page.web?.reload() } label: { Image(systemName: "arrow.clockwise") }
                    .accessibilityLabel(ru ? "Обновить" : "Reload")
            }
            .padding()
            Browser(site: site, page: page)
        }
    }
}

final class Page: NSObject, ObservableObject, WKNavigationDelegate, WKUIDelegate {
    @Published var title = ""
    @Published var canGoBack = false
    var web: WKWebView?

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) { update(webView) }
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { update(webView) }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        title = error.localizedDescription
    }

    // New windows open in the same view. / Новые окна открываются здесь же.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        webView.load(action.request)
        return nil
    }

    private func update(_ web: WKWebView) {
        title = web.url?.host ?? ""
        canGoBack = web.canGoBack
    }
}

struct Browser: UIViewRepresentable {
    let site: Site
    let page: Page

    /// The place works in every frame and before page scripts. / Место работает во всех фреймах и до скриптов страницы.
    static func make(_ site: Site) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        let script = WKUserScript(source: site.script, injectionTime: .atDocumentStart, forMainFrameOnly: false)
        configuration.userContentController.addUserScript(script)
        return WKWebView(frame: .zero, configuration: configuration)
    }

    func makeUIView(context: Context) -> WKWebView {
        let web = Self.make(site)
        web.navigationDelegate = page
        web.uiDelegate = page
        web.allowsBackForwardNavigationGestures = true
        page.web = web
        web.load(URLRequest(url: site.url))
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {}
}
