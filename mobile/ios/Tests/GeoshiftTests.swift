import WebKit
import XCTest
@testable import Geoshift

@MainActor
final class GeoshiftTests: XCTestCase {
    private func message(_ url: String) -> [String: Any] {
        ["cmd": "open", "url": url, "lat": 52.5, "lon": 13.4, "speed": 0.0, "accuracy": 15.0]
    }

    func testOnlyWebAddresses() {
        XCTAssertNotNil(Site(message: message("https://example.com")))
        XCTAssertNil(Site(message: message("file:///etc/passwd")))
        XCTAssertNil(Site(message: message("javascript:alert(1)")))
    }

    func testPageSeesThePlace() async throws {
        let web = Browser.make(try XCTUnwrap(Site(message: message("https://example.com"))))
        web.loadHTMLString("<h1>test</h1>", baseURL: URL(string: "https://example.com"))
        for _ in 0..<100 where web.isLoading { try await Task.sleep(nanoseconds: 100_000_000) }
        let code = "return await new Promise((ok, no) => navigator.geolocation.getCurrentPosition(p => ok([p.coords.latitude, p.coords.longitude]), no))"
        let result = try await web.callAsyncJavaScript(code, contentWorld: .page) as? [Double]
        let point = try XCTUnwrap(result)
        XCTAssertEqual(point[0], 52.5, accuracy: 0.001)
        XCTAssertEqual(point[1], 13.4, accuracy: 0.001)
    }

    func testPanelLoads() async throws {
        let web = PanelView(model: Model()).page
        for name in ["leaflet.css", "style.css", "leaflet.js", "app.js"] { XCTAssertFalse(web.contains("\"\(name)\""), name) }
    }
}

private extension PanelView {
    var page: String { Self.page() }
}
