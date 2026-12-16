// Touch and rotation on the iPhone simulator, which `simctl` cannot do: the
// installed Kečup Viewer (scripts/macos/build-viewer-ios.sh) is driven by
// finger like a customer would. egui draws everything itself, so nothing is
// found by accessibility: buttons are found by reading the screen, each step
// is proven by the screen changing where it should, and every screenshot is
// kept in the result bundle for a person.
import Vision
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

    /// Button texts in the two languages the Viewer speaks.
    private let addComment = ["Add comment", "Pridať pripomienku"]
    private let commentField = ["Comment", "Pripomienka"]
    private let saveComment = ["Save comment", "Uložiť pripomienku"]
    private let unsaved = ["Comments not saved yet", "Pripomienky ešte nie sú uložené"]
    private let saveForAuthor = ["Save comments for the author", "Uložiť pripomienky pre autora"]
    private let sendToAuthor = ["Send comments to the author", "Poslať pripomienky autorovi"]
    private let openComments = ["Open comments", "Otvoriť pripomienky"]
    private let written = "Shelf higher"

    /// A comment written by finger is saved for the author to Documents and
    /// sent with the share sheet, and after the app is ended and started
    /// again it is still there and opens from Documents. Runs first, on the
    /// fresh install test-viewer-ios-touch.sh makes; the script then checks
    /// the files and the Viewer's log.
    func testSaveShareAndReopenComments() throws {
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        _ = settled(named: "c1-opened")

        tap(addComment, named: "c2-add")
        // The field is under its label, so the label is wanted high enough
        // for the field to show too.
        let field = try XCTUnwrap(find(commentField, exact: true, above: 0.82, named: "c3-field"),
                                  "the comment field did not show")
        point(field.x, field.y).withOffset(CGVector(dx: 0, dy: 40)).tap()
        type(written)
        let typing = settled(named: "c4-keyboard")
        print("typed text readable while the keyboard is up: \(locate([written], in: typing) != nil)")
        // A tap outside the field ends typing and puts the keyboard away.
        point(0.5, 0.15).tap()
        _ = settled(named: "c5-typed")
        print("keyboard still up after a tap outside the field: \(app.keyboards.firstMatch.exists)")
        tap(saveComment, named: "c6-save-comment")
        XCTAssertNotNil(find([written], named: "c7-comment"), "the written comment is not listed")
        XCTAssertNotNil(find(unsaved, named: "c7-unsaved"), "a new comment is not marked unsaved")

        tap(saveForAuthor, named: "c8-save")
        XCTAssertNil(find(unsaved, named: "c9-saved"), "the comments are still unsaved after saving them")

        tap(sendToAuthor, named: "c10-send")
        let sheet = app.otherElements["ActivityListView"]
        let close = app.buttons["Close"]
        XCTAssertTrue(waitUntil(10) { sheet.exists || close.exists }, "the share sheet did not open")
        _ = settled(named: "c11-share-sheet")
        print("share sheet texts: \(app.staticTexts.allElementsBoundByIndex.prefix(12).map(\.label))")
        if close.exists {
            close.tap()
        } else {
            point(0.5, 0.5).press(forDuration: 0.05, thenDragTo: point(0.5, 0.98))
        }
        XCTAssertTrue(waitUntil(10) { !sheet.exists && !close.exists }, "the share sheet did not close")
        XCTAssertEqual(app.state, .runningForeground)
        _ = settled(named: "c12-shared")

        // Ended and started again: the kept session shows the comment, and
        // the comments saved for the author open from Documents.
        app.terminate()
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        XCTAssertNotNil(find([written], named: "c13-restarted"), "the comment is gone after a restart")
        let unsavedAfterRestart = find(unsaved, named: "c14-restarted-state") != nil
        print("marked unsaved after the restart: \(unsavedAfterRestart)")
        tap(openComments, named: "c15-open")
        if unsavedAfterRestart {
            // The first tap only warns that unsaved comments would be replaced.
            tap(openComments, named: "c15-open-again")
        }
        XCTAssertNotNil(find([written], named: "c16-reopened"), "the comment is gone after opening the saved file")
        XCTAssertEqual(app.state, .runningForeground)
    }

    private func point(_ x: Double, _ y: Double) -> XCUICoordinate {
        app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y))
    }

    /// Taps the button showing one of `texts`, failing the test without one.
    private func tap(_ texts: [String], named name: String) {
        guard let at = find(texts, named: name) else {
            XCTFail("no \(texts[0]) on screen")
            return
        }
        point(at.x, at.y).tap()
        _ = settled(named: "\(name)-tapped")
    }

    /// Types with the on-screen keyboard like a customer; with a hardware
    /// keyboard connected to the simulator there is none, and XCTest types.
    private func type(_ text: String) {
        let keyboard = app.keyboards.firstMatch
        guard keyboard.waitForExistence(timeout: 5) else {
            print("no on-screen keyboard showed; typing through XCTest")
            app.typeText(text)
            return
        }
        for (index, character) in text.enumerated() {
            let name = character == " " ? "space" : String(character)
            guard let key = [name, name.lowercased(), name.uppercased()]
                .map({ keyboard.keys[$0] }).first(where: { $0.exists })
            else {
                print("the keyboard has no key \(name); typing the rest through XCTest")
                app.typeText(String(text.dropFirst(index)))
                return
            }
            key.tap()
        }
    }

    private func waitUntil(_ seconds: Double, _ condition: () -> Bool) -> Bool {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end {
            if condition() { return true }
            Thread.sleep(forTimeInterval: 0.5)
        }
        return condition()
    }

    /// Where one of `texts` is on screen as a fraction of it, scrolling the
    /// strip under the model down and then up to find it higher than `above`.
    private func find(_ texts: [String], exact: Bool = false, above: Double = 0.95,
                      named name: String) -> CGPoint? {
        let moves = [0] + Array(repeating: 1, count: 5) + Array(repeating: -1, count: 10)
        for (step, move) in moves.enumerated() {
            if move != 0 {
                let (from, to) = move > 0 ? (0.88, 0.7) : (0.7, 0.88)
                point(0.5, from).press(forDuration: 0.05, thenDragTo: point(0.5, to),
                                       withVelocity: 300, thenHoldForDuration: 0.3)
            }
            let shot = settled(named: "\(name)-\(step)", keep: false)
            if let at = locate(texts, in: shot, exact: exact), at.y < above {
                return at
            }
        }
        return nil
    }

    /// Where one of `texts` is read on `shot`, as a fraction of the screen.
    private func locate(_ texts: [String], in shot: XCUIScreenshot, exact: Bool = false) -> CGPoint? {
        guard let image = shot.image.cgImage else { return nil }
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = false
        do {
            try VNImageRequestHandler(cgImage: image).perform([request])
        } catch {
            XCTFail("reading the screen failed: \(error)")
            return nil
        }
        let options: String.CompareOptions = [.caseInsensitive, .diacriticInsensitive]
        for observation in request.results ?? [] {
            guard let read = observation.topCandidates(1).first else { continue }
            for text in texts {
                // A row of buttons may be read as one line; the box is then
                // the part showing `text`. Vision counts from the bottom.
                let box: CGRect?
                if exact {
                    let line = read.string.trimmingCharacters(in: .whitespaces)
                    box = line.compare(text, options: options) == .orderedSame ? observation.boundingBox : nil
                } else if let range = read.string.range(of: text, options: options) {
                    box = (try? read.boundingBox(for: range))?.boundingBox
                } else {
                    box = nil
                }
                if let box {
                    return CGPoint(x: box.midX, y: 1 - box.midY)
                }
            }
        }
        return nil
    }

    /// A screenshot once the Viewer has finished drawing, kept in the result
    /// (when `keep` is false, only when the test fails).
    private func settled(named name: String, keep: Bool = true) -> XCUIScreenshot {
        Thread.sleep(forTimeInterval: 1.5)
        let shot = XCUIScreen.main.screenshot()
        let attachment = XCTAttachment(screenshot: shot)
        attachment.name = name
        attachment.lifetime = keep ? .keepAlways : .deleteOnSuccess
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
