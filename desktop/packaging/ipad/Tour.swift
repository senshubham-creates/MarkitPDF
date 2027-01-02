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
        at(700, 600).tap()
        at(128, 181).press(forDuration: 0.05, thenDragTo: at(440, 183))
        shot("3-marked")
        at(1027, 340).tap()
        type("note")
        shot("4-note")
        // On the page, above the keyboard: puts it away.
        at(700, 380).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
        // The first time folds the wheel up, the second opens it here.
        for _ in 1...2 {
            at(500, 420).press(forDuration: 1.2)
            Thread.sleep(forTimeInterval: 2)
        }
        shot("5-wheel")
        // The Google panel, beside the page.
        at(800, 602).tap()
        Thread.sleep(forTimeInterval: 30)
        shot("6-web")
        at(803, 54).tap()
        Thread.sleep(forTimeInterval: 2)
        shot("6-web-closed")
        XCTAssertEqual(app.state, .runningForeground)
    }

    /// With the iPad's own keyboard.
    func type(_ letters: String) {
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        for k in letters { app.keyboards.keys[String(k)].tap() }
    }

    func testTyping() {
        open()
        // Opening Search is enough to type in it.
        at(1143, 67).tap()
        shot("7-search-opens")
        type("line")
        shot("7-search")
    }

    /// A diagram on the note of `testReading`. (Runs last, by its name.)
    func testWriteDiagram() {
        open()
        at(1066, 67).tap()
        at(1027, 263).tap()
        Thread.sleep(forTimeInterval: 3)
        at(936, 303).tap()
        Thread.sleep(forTimeInterval: 30)
        shot("10-diagram")
        XCTAssertEqual(app.state, .runningForeground)
    }

    func testPicking() {
        app.launch()
        Thread.sleep(forTimeInterval: 4)
        at(521, 331).tap()
        Thread.sleep(forTimeInterval: 30)
        shot("8-picker")
        XCTAssertEqual(app.state, .runningForeground)
    }

    func testReadingAloud() {
        open()
        at(1074, 787).tap()
        Thread.sleep(forTimeInterval: 20)
        shot("9-aloud")
        XCTAssertEqual(app.state, .runningForeground)
    }
}
