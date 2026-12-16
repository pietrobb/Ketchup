// Touch and rotation on the iPhone simulator, which `simctl` cannot do: the
// installed Kečup Viewer (scripts/macos/build-viewer-ios.sh) is driven by
// finger like a customer would. egui draws everything itself, so nothing is
// found by accessibility; each step is proven by the screen changing where it
// should, and every screenshot is kept in the result bundle for a person.
import XCTest

final class ViewerTouchTests: XCTestCase {
    private let app = XCUIApplication(bundleIdentifier: "sk.ketchup.viewer")

    /// The part of the portrait screen under the toolbar where the model and
    /// the strip under it are drawn, as fractions of the screen.
    private let viewerArea = CGRect(x: 0.0, y: 0.12, width: 1.0, height: 0.68)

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

        // A tap on a component shows its name and size in the strip under the
        // model. Where the kitchen is drawn depends on the camera and the
        // strip's height, so its parts are found on the screen and tapped.
        let model = try XCTUnwrap(modelBox(opened), "no model is drawn on the screen")
        print("model drawn at \(model)")
        let modelArea = CGRect(x: 0.0, y: viewerArea.minY, width: 1.0, height: model.maxY - viewerArea.minY)
        let stripArea = CGRect(x: 0.0, y: model.maxY + 0.005, width: 1.0, height: 0.95 - model.maxY - 0.005)
        var selected: XCUIScreenshot?
        for (x, y) in partPoints(opened, in: model).prefix(6) {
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
        point(0.3, model.midY).press(forDuration: 0.05, thenDragTo: point(0.75, model.midY))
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
        pixels(first, area)?.data != pixels(second, area)?.data
    }

    /// The box around the model's parts on `shot`, as fractions of the
    /// screen: the parts are drawn in light colours, the background, the
    /// grid, the strip and its buttons in greys.
    private func modelBox(_ shot: XCUIScreenshot) -> CGRect? {
        guard let bitmap = pixels(shot, viewerArea) else { return nil }
        var (minX, minY, maxX, maxY, count) = (Int.max, Int.max, Int.min, Int.min, 0)
        for y in stride(from: 0, to: bitmap.height, by: 4) {
            for x in stride(from: 0, to: bitmap.width, by: 4) where bitmap.isPart(x, y) {
                (minX, minY, maxX, maxY) = (min(minX, x), min(minY, y), max(maxX, x), max(maxY, y))
                count += 1
            }
        }
        guard count >= 50 else { return nil }
        let w = Double(bitmap.width), h = Double(bitmap.height)
        return CGRect(x: viewerArea.minX + Double(minX) / w * viewerArea.width,
                      y: viewerArea.minY + Double(minY) / h * viewerArea.height,
                      width: Double(maxX - minX) / w * viewerArea.width,
                      height: Double(maxY - minY) / h * viewerArea.height)
    }

    /// Places inside `box` where a part is drawn on `shot`, nearest to the
    /// box's middle first.
    private func partPoints(_ shot: XCUIScreenshot, in box: CGRect) -> [(Double, Double)] {
        guard let bitmap = pixels(shot, viewerArea) else { return [] }
        var found: [(Double, Double)] = []
        for row in 1...7 {
            for column in 1...7 {
                let x = box.minX + box.width * Double(column) / 8
                let y = box.minY + box.height * Double(row) / 8
                let px = Int((x - viewerArea.minX) / viewerArea.width * Double(bitmap.width))
                let py = Int((y - viewerArea.minY) / viewerArea.height * Double(bitmap.height))
                if bitmap.isPart(px, py) { found.append((x, y)) }
            }
        }
        return found.sorted {
            hypot($0.0 - box.midX, $0.1 - box.midY) < hypot($1.0 - box.midX, $1.1 - box.midY)
        }
    }

    private func pixels(_ shot: XCUIScreenshot, _ area: CGRect) -> Bitmap? {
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
        return drawn ? Bitmap(data: data, width: part.width, height: part.height) : nil
    }
}

/// RGBA bytes of part of a screenshot, top row first.
private struct Bitmap {
    let data: Data
    let width: Int
    let height: Int

    /// Whether the pixel is coloured and light, as the model's parts are.
    func isPart(_ x: Int, _ y: Int) -> Bool {
        guard x >= 0, y >= 0, x < width, y < height else { return false }
        let at = (y * width + x) * 4
        let (r, g, b) = (Int(data[at]), Int(data[at + 1]), Int(data[at + 2]))
        let high = max(r, g, b), low = min(r, g, b)
        return high > 140 && high - low > 40
    }
}
