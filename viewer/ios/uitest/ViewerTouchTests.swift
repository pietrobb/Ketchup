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
        let field = try XCTUnwrap(find(commentField, exact: true, above: 0.95, named: "c3-field"),
                                  "the comment field did not show")
        point(field.x, field.y).withOffset(CGVector(dx: 0, dy: 40)).tap()
        type(written)
        // The panels rise over the keyboard, so the customer sees the text;
        // saving and sending are checked even when this fails.
        let typing = settled(named: "c4-keyboard")
        continueAfterFailure = true
        XCTAssertNotNil(locate([written], in: typing), "the typed text is hidden under the keyboard")
        continueAfterFailure = false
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

    /// "Open in" from the Files app, as a customer does with a package the
    /// manufacturer sent: test-viewer-ios-touch.sh put kitchen.ketchup-view in
    /// On My iPhone, outside the Viewer. Shared from Files to the Viewer, iOS
    /// copies it into the Viewer's tmp and starts the Viewer, which moves it to
    /// Documents/Inbox and opens it; the script then checks the copy and what
    /// the Viewer opened.
    /// Named to run after the other tests, which want the fresh install.
    func testViewerOpensPackageSharedFromFiles() throws {
        app.terminate()
        let files = XCUIApplication(bundleIdentifier: "com.apple.DocumentsApp")
        // Files, and the share sheet it shows, follow the simulator's
        // language; English is asked for, Slovak still matched below.
        files.launchArguments += ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        files.launch()
        XCTAssertTrue(files.wait(for: .runningForeground, timeout: 30), "the Files app did not start")
        // Files may open in Recents; Browse tapped again goes back to its
        // list of places.
        let browse = files.tabBars.buttons.matching(labelIn: ["Browse", "Prechádzať"]).firstMatch
        if browse.waitForExistence(timeout: 10) {
            browse.tap()
            browse.tap()
        }
        let onMyIPhone = files.staticTexts.matching(labelIn: ["On My iPhone", "Na mojom iPhone"]).firstMatch
        if onMyIPhone.waitForExistence(timeout: 10) {
            onMyIPhone.tap()
        }
        // The Viewer's own folder is named Ketchup Viewer, so only the file
        // put in On My iPhone starts with kitchen.
        let kitchen = files.cells.matching(NSPredicate(format: "label BEGINSWITH[c] 'kitchen'")).firstMatch
        let listed = kitchen.waitForExistence(timeout: 15)
        _ = settled(named: "o1-on-my-iphone")
        if !listed {
            print("Files shows: \(files.debugDescription)")
        }
        XCTAssertTrue(listed, "kitchen.ketchup-view is not listed in On My iPhone")

        kitchen.press(forDuration: 1.0)
        let share = files.buttons.matching(labelIn: ["Share", "Zdieľať"]).firstMatch
        let menu = share.waitForExistence(timeout: 10)
        _ = settled(named: "o2-menu")
        if !menu {
            print("File menu shows: \(files.debugDescription)")
        }
        XCTAssertTrue(menu, "the file's menu has no Share")
        share.tap()
        // Exactly the app's icon: the sheet's header caption under the file
        // name reads "Ketchup Viewer Package · 617 kB" and does nothing when tapped.
        let viewer = files.descendants(matching: .any)
            .matching(NSPredicate(format: "label == 'Ketchup Viewer' AND NOT (identifier BEGINSWITH 'LP.')"))
            .firstMatch
        let offered = viewer.waitForExistence(timeout: 15)
        _ = settled(named: "o3-share-sheet")
        if !offered {
            print("Share sheet shows: \(files.debugDescription)")
        }
        XCTAssertTrue(offered, "the share sheet does not offer Ketchup Viewer")

        viewer.tap()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30), "Open in did not start the Viewer")
        // The Viewer first shows its kept session, the same kitchen, then
        // looks for a package just brought every second; the test ending
        // stops the app, so it is given time to open the brought one.
        Thread.sleep(forTimeInterval: 5)
        let opened = settled(named: "o4-opened")
        XCTAssertNotNil(modelBox(opened), "no model is drawn after Open in")
    }

    /// What the author's export crates/ketchup-app/tests/fixtures/
    /// viewer_round_trip/model.ketchup-view holds: one HPL board, its scene,
    /// its two notes and the scene's dimension.
    private let scene = ["Desk for Jana"]
    private let notes = ["HPL 0.8 mm on both faces", "Under the window"]
    // Vision without language correction reads the drawn "600 mm" as "600mm".
    private let dimension = ["600 mm", "600mm"]
    private let showDimensions = ["Show dimensions", "Zobraziť kóty"]
    // Once its menu has been open, Vision reads the "Pohľady" button as "Pohl'ady".
    private let views = ["Views", "Pohľady", "Pohl'ady"]
    private let boardComment = "Make the board 20 mm thicker"

    /// The customer's whole round on the author's export: the scene, the
    /// dimension switched off and on, the board's notes, then a comment by
    /// Jana with one arrow whose tip is on the board, in a view of her own,
    /// saved for the author to Documents. test-viewer-ios-touch.sh installs
    /// the Viewer fresh with only that export in Documents, runs this test
    /// alone and checks the saved file with check_viewer_ios_arrow.py.
    func testCommentWithArrowForTheAuthor() throws {
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        XCTAssertNotNil(find(scene, named: "r1-desk"), "the Viewer does not show the desk export's scene")

        // The scene's dimension is drawn, and the switch hides and shows it.
        let opened = settled(named: "r2-opened")
        let model = try XCTUnwrap(modelBox(opened), "no model is drawn on the screen")
        let modelArea = CGRect(x: 0, y: viewerArea.minY, width: 1, height: model.maxY - viewerArea.minY)
        XCTAssertNotNil(locate(dimension, in: opened), "the scene's dimension is not drawn")
        switchDimensions(named: "d1-off")
        XCTAssertNil(locate(dimension, in: settled(named: "d2-hidden")), "switched off, the dimension is still drawn")
        switchDimensions(named: "d3-on")
        let shown = settled(named: "d4-shown")
        XCTAssertNotNil(locate(dimension, in: shown), "switched on again, the dimension is not drawn")

        // Turned away and back: tapping the scene shows the author's view again.
        point(0.3, model.midY).press(forDuration: 0.05, thenDragTo: point(0.6, model.midY - 0.04))
        let away = settled(named: "s1-turned")
        XCTAssertGreaterThan(changedShare(shown, away, in: modelArea), 0.02, "dragging a finger did not turn the model")
        tap(scene, named: "s2-scene")
        let back = settled(named: "s3-scene-again")
        XCTAssertLessThan(changedShare(shown, back, in: modelArea), 0.005,
                          "tapping the scene did not bring the author's view back")

        // The board is tapped: it is selected and both its notes show.
        let board = try XCTUnwrap(partPoints(back, in: model).first, "the board is not drawn")
        point(board.0, board.1).tap()
        for (index, note) in notes.enumerated() {
            XCTAssertNotNil(find([note], named: "r3-note-\(index)"), "the board's note \"\(note)\" does not show")
        }

        // Turned to a view of the customer's own.
        point(0.3, model.midY).press(forDuration: 0.05, thenDragTo: point(0.6, model.midY - 0.04))
        let turned = settled(named: "r4-turned")
        XCTAssertGreaterThan(changedShare(back, turned, in: modelArea), 0.02, "dragging a finger did not turn the model")

        tap(addComment, named: "r5-add")
        let field = try XCTUnwrap(find(commentField, exact: true, above: 0.95, named: "r6-field"),
                                  "the comment field did not show")
        point(field.x, field.y).withOffset(CGVector(dx: 0, dy: 40)).tap()
        type(boardComment)
        closeKeyboard(named: "r7-typed")
        // With the board selected its panel pushes the form down, so the
        // name field is under its label more tightly than the comment field.
        let name = try XCTUnwrap(find(["Your name (optional)", "Vaše meno (nepovinné)"], exact: true, above: 0.95,
                                      named: "r8-name"), "the name field did not show")
        point(name.x, name.y).withOffset(CGVector(dx: 0, dy: 21)).tap()
        type("Jana")
        closeKeyboard(named: "r9-named")
        XCTAssertNotNil(find([notes[0]], named: "r9-still-selected"), "closing the keyboard deselected the board")

        // The arrow: its tip on the board, then its tail beside the model.
        tap(["Add arrow", "Pridať šípku"], named: "r10-arrow")
        let placing = settled(named: "r11-placing")
        let now = try XCTUnwrap(modelBox(placing), "the turned model is not drawn")
        let tip = try XCTUnwrap(partPoints(placing, in: now).first, "the turned board is not drawn")
        point(tip.0, tip.1).tap()
        _ = settled(named: "r12-tip")
        point(0.1, viewerArea.minY + 0.03).tap()
        XCTAssertNotNil(find(["Arrows: 1", "Šípky: 1"], named: "r13-arrows"), "the arrow was not placed")

        tap(saveComment, named: "r14-save-comment")
        XCTAssertNotNil(find([boardComment], named: "r15-listed"), "the comment is not listed")
        tap(saveForAuthor, named: "r16-save")
        XCTAssertNil(find(unsaved, named: "r17-saved"), "the comments are still unsaved after saving them")
        XCTAssertEqual(app.state, .runningForeground)
    }

    /// Closes the on-screen keyboard like a customer: a tap on the Comments
    /// heading, off the 3D view, so the selected part stays selected.
    private func closeKeyboard(named name: String) {
        let shot = settled(named: name)
        guard let at = locate(["Comments", "Pripomienky"], in: shot, exact: true) else {
            XCTFail("the Comments heading is not on screen to close the keyboard")
            return
        }
        point(at.x, at.y).tap()
        _ = settled(named: "\(name)-closed")
        XCTAssertFalse(app.keyboards.firstMatch.exists, "tapping the Comments heading did not close the keyboard")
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

    /// On a phone the Viewer folds the views and switches into the Views
    /// menu, so the dimension switch is tapped there; a menu left open is
    /// closed so it does not cover the model.
    private func switchDimensions(named name: String) {
        tap(views, named: "\(name)-views")
        tap(showDimensions, named: name)
        if locate(showDimensions, in: settled(named: "\(name)-closed", keep: false)) != nil {
            tap(views, named: "\(name)-close")
        }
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
            // The Viewer does not capitalise by itself, so a capital letter is
            // Shift and then the letter.
            if character.isUppercase, !keyboard.keys[name].exists {
                let shift = keyboard.buttons["shift"]
                if shift.exists { shift.tap() } else { print("the keyboard has no Shift; typing \(name) small") }
            }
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
                let found = XCTAttachment(screenshot: shot)
                found.name = name
                found.lifetime = .keepAlways
                add(found)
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
        pixels(first, area)?.data != pixels(second, area)?.data
    }

    /// The share of pixels that differ between two screenshots in a part of
    /// the screen, 1 when either cannot be read.
    private func changedShare(_ first: XCUIScreenshot, _ second: XCUIScreenshot, in area: CGRect) -> Double {
        guard let a = pixels(first, area), let b = pixels(second, area), a.data.count == b.data.count,
              !a.data.isEmpty
        else { return 1 }
        var changed = 0
        a.data.withUnsafeBytes { x in
            b.data.withUnsafeBytes { y in
                for at in stride(from: 0, to: x.count, by: 4) {
                    let red: Int = abs(Int(x[at]) - Int(y[at]))
                    let green: Int = abs(Int(x[at + 1]) - Int(y[at + 1]))
                    let blue: Int = abs(Int(x[at + 2]) - Int(y[at + 2]))
                    if red + green + blue > 24 {
                        changed += 1
                    }
                }
            }
        }
        return Double(changed) / Double(a.data.count / 4)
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

private extension XCUIElementQuery {
    /// Elements whose label is one of the texts, for system apps that speak
    /// the simulator's language.
    func matching(labelIn labels: [String]) -> XCUIElementQuery {
        matching(NSPredicate(format: "label IN %@", labels))
    }
}
