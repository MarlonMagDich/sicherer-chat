import XCTest

final class StartTests: XCTestCase {
    func testStartet() {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.staticTexts["Sicherer Chat"].waitForExistence(timeout: 10))
    }
}
