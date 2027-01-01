import XCTest

/// Uses the app on a simulated iPad as a person would, and takes a picture of
/// each step. Set TEST_RUNNER_PDF (a PDF's path) and TEST_RUNNER_SHOTS (a
/// folder) when running it. Places are in points on an 11-inch iPad Pro.
final class Tour: XCTestCase {
    let env = ProcessInfo.processInfo.environment
    let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = true
        XCUIDevice.shared.orientation = .landscapeLeft
    }

    func at(_ x: Double, _ y: Double) -> XCUICoordinate {
        app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
    }

    func shot(_ name: String) {
        Thread.sleep(forTimeInterval: 1)
        let png = XCUIScreen.main.screenshot().pngRepresentation
        try? png.write(to: URL(fileURLWithPath: env["SHOTS"]!).appendingPathComponent("\(name).png"))
    }

    func testStartScreen() {
        app.launch()
        Thread.sleep(forTimeInterval: 4)
        XCTAssertEqual(app.state, .runningForeground)
        shot("1-start")
    }

    func testReading() {
        app.launchArguments = [env["PDF"]!]
        app.launch()
        Thread.sleep(forTimeInterval: 4)
        shot("2-reading")
        at(400, 400).press(forDuration: 1)
        shot("3-wheel")
        XCTAssertEqual(app.state, .runningForeground)
    }
}
