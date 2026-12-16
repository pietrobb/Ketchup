// Touch and rotation on the iPhone simulator, which `simctl` cannot do: the
// installed Kečup Viewer (scripts/macos/build-viewer-ios.sh) is driven by
// finger like a customer would. egui draws everything itself, so nothing is
// found by accessibility; each step is proven by the screen changing where it
// should, and every screenshot is kept in the result bundle for a person.
import XCTest

final class ViewerTouchTests: XCTestCase {
    private let app = XCUIApplication(bundleIdentifier: "sk.ketchup.viewer")

    /// Where the model is drawn and where the component strip is, as
    /// fractions of the portrait screen: the strip sits under the model and
    /// above the home indicator.
    private let modelArea = CGRect(x: 0.05, y: 0.12, width: 0.9, height: 0.4)
    private let stripArea = CGRect(x: 0.0, y: 0.62, width: 1.0, height: 0.33)

    override func setUp() {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
    }

    override func tearDown() {
        XCUIDevice.shared.orientation = .portrait
    }

    func testTapOrbitPinchAndRotation() throws {
        // The kept session reopens the package build-viewer-ios.sh put in
        // Documents, with the camera fitted to the model.
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        let opened = settled(named: "1-opened")

        // A tap on a component shows its name and size under the model. The
        // fitted kitchen fills the middle of the model area, but a tap may
        // still land between two parts, so a few places are tried.
        var selected: XCUIScreenshot?
        for (x, y) in [(0.5, 0.32), (0.4, 0.28), (0.6, 0.36), (0.5, 0.22), (0.35, 0.4), (0.65, 0.25)] {
            point(x, y).tap()
            let shot = settled(named: "2-tap-\(x)-\(y)")
            if differs(opened, shot, in: stripArea) {
                selected = shot
                break
            }
        }
        let afterTap = try XCTUnwrap(selected, "no tap on the model selected a component")
        XCTAssertEqual(app.state, .runningForeground)

        // One finger orbits: the model turns.
        point(0.3, 0.3).press(forDuration: 0.05, thenDragTo: point(0.75, 0.33))
        let orbited = settled(named: "3-orbited")
        XCTAssertTrue(differs(afterTap, orbited, in: modelArea), "dragging a finger did not turn the model")
        XCTAssertEqual(app.state, .runningForeground)

        // Two fingers spreading zoom in.
        app.pinch(withScale: 2.0, velocity: 1.0)
        let zoomed = settled(named: "4-pinched")
        XCTAssertTrue(differs(orbited, zoomed, in: modelArea), "pinching did not zoom the model")
        XCTAssertEqual(app.state, .runningForeground)

        // Landscape and back: the app keeps running and redraws in the new
        // shape; whether the model and the strip keep out of the notch and the
        // home indicator is for a person to see on these screenshots. Both
        // turns are checked even when the first check fails.
        continueAfterFailure = true
        XCUIDevice.shared.orientation = .landscapeLeft
        let landscape = settled(named: "5-landscape")
        print("landscape screenshot \(landscape.image.size), app frame \(app.frame)")
        XCTAssertGreaterThan(landscape.image.size.width, landscape.image.size.height, "the screen did not turn")
        XCTAssertEqual(app.state, .runningForeground)
        XCUIDevice.shared.orientation = .portrait
        let portrait = settled(named: "6-portrait-again")
        print("portrait screenshot \(portrait.image.size), app frame \(app.frame)")
        XCTAssertLessThan(portrait.image.size.width, portrait.image.size.height, "the screen did not turn back")
        XCTAssertEqual(app.state, .runningForeground)
    }

    private func point(_ x: Double, _ y: Double) -> XCUICoordinate {
        app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y))
    }

    /// A screenshot once the Viewer has finished drawing, kept in the result.
    private func settled(named name: String) -> XCUIScreenshot {
        Thread.sleep(forTimeInterval: 1.5)
        let shot = XCUIScreen.main.screenshot()
        let attachment = XCTAttachment(screenshot: shot)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
        return shot
    }

    /// Whether two screenshots differ in a part of the screen given as
    /// fractions; the status bar clock is outside every part compared.
    private func differs(_ first: XCUIScreenshot, _ second: XCUIScreenshot, in area: CGRect) -> Bool {
        pixels(first, area) != pixels(second, area)
    }

    private func pixels(_ shot: XCUIScreenshot, _ area: CGRect) -> Data? {
        guard let image = shot.image.cgImage else { return nil }
        let width = CGFloat(image.width), height = CGFloat(image.height)
        let crop = CGRect(x: area.minX * width, y: area.minY * height,
                          width: area.width * width, height: area.height * height).integral
        guard let part = image.cropping(to: crop) else { return nil }
        // Drawn into a fixed format so the bytes compare equal when the
        // pixels do.
        let bytesPerRow = part.width * 4
        var data = Data(count: bytesPerRow * part.height)
        let drawn: Bool = data.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: part.width, height: part.height,
                                          bitsPerComponent: 8, bytesPerRow: bytesPerRow,
                                          space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
            else { return false }
            context.draw(part, in: CGRect(x: 0, y: 0, width: part.width, height: part.height))
            return true
        }
        return drawn ? data : nil
    }
}
