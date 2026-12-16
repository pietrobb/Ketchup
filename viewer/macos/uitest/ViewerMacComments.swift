import XCTest

// V9j macOS: drives the already running "Ketchup Viewer.app" (opened with
// `open -a <bundle> model.ketchup-view`) by its AccessKit labels, and clicks
// on the model by coordinates found in window screenshots.
final class ViewerMacComments: XCTestCase {
    let app = XCUIApplication(url: URL(fileURLWithPath: ProcessInfo.processInfo.environment["V9J_APP"] ?? "/private/tmp/v9j-mac/Ketchup Viewer.app"))
    var frameCache: CGRect?
    let folder = ProcessInfo.processInfo.environment["V9J_FOLDER"] ?? "/private/tmp/v9j-macwork"

    override func setUp() {
        continueAfterFailure = false
    }

    func testCommentWithArrowForTheAuthor() throws {
        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        let window = app.windows.firstMatch
        XCTAssertTrue(window.waitForExistence(timeout: 10))
        print("WINDOW \(window.frame)")
        print("TREE-START\n\(app.debugDescription)\nTREE-END")
        XCTAssertTrue(label(["Desk for Jana"]).waitForExistence(timeout: 10), "the desk export is not shown")

        let view = viewport(window)
        print("VIEWPORT \(view)")
        let opened = shot(window, "m1-opened")
        let box = try XCTUnwrap(modelBox(opened, window: window, in: view), "no model is drawn")
        let board = try XCTUnwrap(partPoints(opened, window: window, in: box).first, "the board is not drawn")
        click(window, board)
        XCTAssertTrue(label(["HPL 0.8 mm on both faces"]).waitForExistence(timeout: 5), "clicking the board did not select it")
        _ = shot(window, "m2-selected")

        // Orbit: left button drag in the 3D view.
        let from = CGPoint(x: view.minX + view.width * 0.3, y: view.midY)
        let to = CGPoint(x: view.minX + view.width * 0.55, y: view.midY - view.height * 0.08)
        coordinate(window, from).press(forDuration: 0.1, thenDragTo: coordinate(window, to))
        let turned = shot(window, "m3-turned")
        XCTAssertNotEqual(opened.pngRepresentation, turned.pngRepresentation, "dragging did not turn the model")

        button(["Add comment", "Pridať pripomienku"]).click()
        _ = shot(window, "m4-add")
        typeInto(["Comment", "Pripomienka"], "Make the board 20 mm thicker", window: window)
        typeInto(["Your name (optional)", "Vaše meno (nepovinné)"], "Jana", window: window)
        _ = shot(window, "m5-typed")

        button(["Add arrow", "Pridať šípku"]).click()
        let placing = shot(window, "m6-placing")
        let now = try XCTUnwrap(modelBox(placing, window: window, in: view), "the turned model is not drawn")
        let tip = try XCTUnwrap(partPoints(placing, window: window, in: now).first, "the turned board is not drawn")
        click(window, tip)
        _ = shot(window, "m7-tip")
        let tail = try XCTUnwrap(emptyPoint(placing, window: window, in: view), "no empty space beside the model")
        click(window, tail)
        XCTAssertTrue(label(["Arrows: 1", "Šípky: 1"]).waitForExistence(timeout: 5), "the arrow was not placed")
        _ = shot(window, "m8-arrows")

        button(["Save comment", "Uložiť pripomienku"]).click()
        XCTAssertTrue(label(["Make the board 20 mm thicker"]).waitForExistence(timeout: 5), "the comment is not listed")
        _ = shot(window, "m9-listed")

        button(["Save comments for the author", "Uložiť pripomienky pre autora"]).click()
        let panel = app.dialogs.firstMatch.exists ? app.dialogs.firstMatch : app.sheets.firstMatch
        XCTAssertTrue(panel.waitForExistence(timeout: 10), "the save dialog did not show")
        Thread.sleep(forTimeInterval: 1)
        app.typeKey("g", modifierFlags: [.command, .shift])
        Thread.sleep(forTimeInterval: 1)
        app.typeText(folder)
        Thread.sleep(forTimeInterval: 0.5)
        app.typeKey(.return, modifierFlags: [])
        Thread.sleep(forTimeInterval: 1.5)
        let named = app.textFields["saveAsNameTextField"]
        let name = named.exists ? named : panel.textFields.firstMatch
        if name.exists { name.click() }
        // Cmd+A does not select the name in the macOS save panel here; delete it instead.
        app.typeKey(.rightArrow, modifierFlags: .command)
        let old = (name.value as? String) ?? ""
        app.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: old.count + 2))
        app.typeText("macos.ketchup-comments")
        attach(XCUIScreen.main.screenshot(), "m10-save-dialog")
        app.typeKey(.return, modifierFlags: [])
        Thread.sleep(forTimeInterval: 2)
        // A "replace?" or "use extension?" question, if any.
        for text in ["Replace", "Nahradiť", "Use .ketchup-comments", "Použiť .ketchup-comments"] where app.buttons[text].exists {
            app.buttons[text].click()
        }
        Thread.sleep(forTimeInterval: 1)
        XCTAssertFalse(label(["Comments not saved yet", "Pripomienky ešte nie sú uložené"]).exists,
                       "the comments are still unsaved after saving them")
        _ = shot(window, "m11-saved")
        XCTAssertTrue(FileManager.default.fileExists(atPath: folder + "/macos.ketchup-comments"), "no macos.ketchup-comments")
    }

    // MARK: helpers

    private func any(_ texts: [String]) -> NSPredicate {
        NSPredicate(format: "label IN %@ OR title IN %@ OR value IN %@", texts, texts, texts)
    }

    private func label(_ texts: [String]) -> XCUIElement {
        app.descendants(matching: .any).matching(any(texts)).firstMatch
    }

    private func button(_ texts: [String]) -> XCUIElement {
        let b = label(texts)
        XCTAssertTrue(b.waitForExistence(timeout: 5), "no button \(texts[0])")
        return b
    }

    /// Clicks the text field labelled `texts` (or just below its label) and types.
    private func typeInto(_ texts: [String], _ text: String, window: XCUIElement) {
        let fields = app.textFields.matching(any(texts)).firstMatch
        let views = app.textViews.matching(any(texts)).firstMatch
        if fields.waitForExistence(timeout: 3) {
            fields.click()
        } else if views.exists {
            views.click()
        } else {
            let caption = label(texts)
            XCTAssertTrue(caption.waitForExistence(timeout: 3), "no field \(texts[0])")
            print("FIELD by caption \(caption.frame) \(caption.elementType.rawValue)")
            caption.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
                .withOffset(CGVector(dx: 0, dy: caption.frame.height / 2 + 10)).click()
        }
        Thread.sleep(forTimeInterval: 0.5)
        app.typeText(text)
        Thread.sleep(forTimeInterval: 0.5)
    }

    /// The 3D view: the largest leaf element, or the window.
    private func viewport(_ window: XCUIElement) -> CGRect {
        let all = app.descendants(matching: .any).allElementsBoundByIndex
        var best = CGRect.zero
        for e in all {
            let f = e.frame
            guard f.width > 100, f.height > 100, f != window.frame, f.width * f.height < window.frame.width * window.frame.height * 0.95 else { continue }
            if e.children(matching: .any).count == 0, f.width * f.height > best.width * best.height {
                best = f
            }
        }
        return best == .zero ? window.frame : best
    }

    private func coordinate(_ window: XCUIElement, _ p: CGPoint) -> XCUICoordinate {
        window.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: p.x - window.frame.minX, dy: p.y - window.frame.minY))
    }

    private func click(_ window: XCUIElement, _ p: CGPoint) {
        coordinate(window, p).click()
    }

    private func shot(_ window: XCUIElement, _ name: String) -> XCUIScreenshot {
        Thread.sleep(forTimeInterval: 1.0)
        frameCache = window.frame
        let s = window.screenshot()
        attach(s, name)
        return s
    }

    private func attach(_ s: XCUIScreenshot, _ name: String) {
        let a = XCTAttachment(screenshot: s)
        a.name = name
        a.lifetime = .keepAlways
        add(a)
    }

    private func bitmap(_ s: XCUIScreenshot) -> Bitmap? {
        guard let image = s.image.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return nil }
        let bytesPerRow = image.width * 4
        var data = Data(count: bytesPerRow * image.height)
        let ok: Bool = data.withUnsafeMutableBytes { buffer in
            guard let c = CGContext(data: buffer.baseAddress, width: image.width, height: image.height,
                                    bitsPerComponent: 8, bytesPerRow: bytesPerRow,
                                    space: CGColorSpaceCreateDeviceRGB(),
                                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            c.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            return true
        }
        return ok ? Bitmap(data: data, width: image.width, height: image.height) : nil
    }

    /// Screen point -> pixel in the window screenshot.
    private func pixel(_ b: Bitmap, _ window: XCUIElement, _ p: CGPoint) -> (Int, Int) {
        let f = frameCache ?? window.frame
        frameCache = f
        let sx = Double(b.width) / f.width, sy = Double(b.height) / f.height
        return (Int((p.x - f.minX) * sx), Int((p.y - f.minY) * sy))
    }

    private func modelBox(_ s: XCUIScreenshot, window: XCUIElement, in view: CGRect) -> CGRect? {
        guard let b = bitmap(s) else { return nil }
        var (minX, minY, maxX, maxY, count) = (Double.infinity, Double.infinity, -Double.infinity, -Double.infinity, 0)
        for y in stride(from: view.minY + 4, to: view.maxY - 4, by: 4) {
            for x in stride(from: view.minX + 4, to: view.maxX - 4, by: 4) {
                let (px, py) = pixel(b, window, CGPoint(x: x, y: y))
                if b.isPart(px, py) {
                    (minX, minY, maxX, maxY) = (min(minX, x), min(minY, y), max(maxX, x), max(maxY, y))
                    count += 1
                }
            }
        }
        guard count >= 50 else { return nil }
        return CGRect(x: minX, y: minY, width: maxX - minX, height: maxY - minY)
    }

    private func partPoints(_ s: XCUIScreenshot, window: XCUIElement, in box: CGRect) -> [CGPoint] {
        guard let b = bitmap(s) else { return [] }
        var found: [CGPoint] = []
        for row in 1...7 {
            for column in 1...7 {
                let p = CGPoint(x: box.minX + box.width * Double(column) / 8, y: box.minY + box.height * Double(row) / 8)
                let (px, py) = pixel(b, window, p)
                if b.isPart(px, py) { found.append(p) }
            }
        }
        return found.sorted { hypot($0.x - box.midX, $0.y - box.midY) < hypot($1.x - box.midX, $1.y - box.midY) }
    }

    /// A point in the 3D view with no part within 30 points, nearest the
    /// upper left.
    private func emptyPoint(_ s: XCUIScreenshot, window: XCUIElement, in view: CGRect) -> CGPoint? {
        guard let b = bitmap(s) else { return nil }
        for y in stride(from: view.minY + 40, to: view.maxY - 40, by: 20) {
            for x in stride(from: view.minX + 40, to: view.maxX - 40, by: 20) {
                var clear = true
                for dy in stride(from: -30.0, through: 30, by: 10) {
                    for dx in stride(from: -30.0, through: 30, by: 10) {
                        let (px, py) = pixel(b, window, CGPoint(x: x + dx, y: y + dy))
                        if b.isPart(px, py) || !b.isScene(px, py) { clear = false }
                    }
                }
                if clear { return CGPoint(x: x, y: y) }
            }
        }
        return nil
    }
}

private struct Bitmap {
    let data: Data
    let width: Int
    let height: Int

    func isPart(_ x: Int, _ y: Int) -> Bool {
        guard x >= 0, y >= 0, x < width, y < height else { return false }
        let at = (y * width + x) * 4
        let (r, g, b) = (Int(data[at]), Int(data[at + 1]), Int(data[at + 2]))
        let high = max(r, g, b), low = min(r, g, b)
        return high > 140 && high - low > 40
    }

    /// Dark 3D-view background or grid line (the panels and toolbar are light).
    func isScene(_ x: Int, _ y: Int) -> Bool {
        guard x >= 0, y >= 0, x < width, y < height else { return false }
        let at = (y * width + x) * 4
        return max(Int(data[at]), Int(data[at + 1]), Int(data[at + 2])) < 120
    }
}
