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

    func open() {
        app.launchArguments = [env["PDF"]!]
        app.launch()
        Thread.sleep(forTimeInterval: 4)
    }

    func testReading() {
        open()
        shot("2-reading")
        // Along a line of text: a highlight, and its note.
        at(120, 250).press(forDuration: 0.05, thenDragTo: at(420, 250))
        shot("3-marked")
        at(500, 420).press(forDuration: 1)
        shot("4-wheel")
        XCTAssertEqual(app.state, .runningForeground)
    }

    func testTyping() {
        open()
        at(1143, 68).tap()
        at(1030, 179).tap()
        Thread.sleep(forTimeInterval: 1)
        XCTAssertTrue(app.keyboards.firstMatch.exists)
        for k in ["t", "h", "e"] { app.keyboards.keys[k].tap() }
        shot("5-search")
        at(300, 300).tap()
        shot("6-typed")
    }

    func testPicking() {
        app.launch()
        Thread.sleep(forTimeInterval: 4)
        at(530, 440).tap()
        Thread.sleep(forTimeInterval: 2)
        shot("7-picker")
    }

    func testVoiceAndWeb() {
        open()
        at(1073, 787).tap()
        Thread.sleep(forTimeInterval: 6)
        shot("8-aloud")
        XCTAssertEqual(app.state, .runningForeground)
    }
}
