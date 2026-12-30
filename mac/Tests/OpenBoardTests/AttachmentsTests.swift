import AppKit
import OpenBoardCore
import XCTest
@testable import OpenBoard

final class AttachmentsTests: XCTestCase {
    @MainActor private func makeDiskModel() throws -> (AppModel, ProjectStore, TaskItem, URL, () -> Void) {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("openboard-attachments-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let storePath = dir.appendingPathComponent("store.sqlite").path
        let store = try ProjectStore.open(path: storePath)
        let project = try store.createProject(name: "Attachments Test")
        let todo = try XCTUnwrap(store.lanes(projectId: project.id).first { $0.status == .todo })
        let task = try store.createTask(laneId: todo.id, title: "Has files", atTop: false)
        let suite = "OpenBoard-attachments-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        let model = AppModel(store: store, storePath: storePath, defaults: defaults)
        model.destination = .project(project.id)
        return (model, store, task, dir, {
            defaults.removePersistentDomain(forName: suite)
            try? FileManager.default.removeItem(at: dir)
        })
    }

    @MainActor func testAttachLocateMissingAndRemove() async throws {
        let (model, _, task, dir, cleanup) = try makeDiskModel()
        defer { cleanup() }

        let fileURL = dir.appendingPathComponent("spec.txt")
        try Data("hello attachments".utf8).write(to: fileURL)

        let attachment = try XCTUnwrap(model.attachFile(at: fileURL, to: task.id))
        XCTAssertEqual(attachment.filename, "spec.txt")
        XCTAssertEqual(attachment.mimeType, "text/plain")
        XCTAssertEqual(attachment.sizeBytes, Int64("hello attachments".utf8.count))
        XCTAssertEqual(model.attachments(for: task.id), [attachment])

        guard case .available(let storedURL) = model.attachmentLocation(id: attachment.id) else {
            return XCTFail("Expected stored attachment to be available")
        }
        XCTAssertEqual(try Data(contentsOf: storedURL), Data("hello attachments".utf8))

        // Removing the backing file on disk surfaces an honest missing state.
        try FileManager.default.removeItem(at: storedURL)
        XCTAssertEqual(model.attachmentLocation(id: attachment.id), .missing(storedURL))

        // Opening a missing file sets an honest error instead of silently doing nothing.
        model.openAttachment(attachment)
        XCTAssertNotNil(model.errorMessage)
        model.errorMessage = nil

        // Metadata removal still succeeds when the backing file is gone.
        model.removeAttachment(attachment)
        XCTAssertTrue(model.attachments(for: task.id).isEmpty)
        XCTAssertNil(model.errorMessage)
    }

    @MainActor func testAttachFilesReportsPartialFailure() async throws {
        let (model, _, task, dir, cleanup) = try makeDiskModel()
        defer { cleanup() }

        let goodURL = dir.appendingPathComponent("notes.md")
        try Data("# Notes".utf8).write(to: goodURL)
        let folderURL = dir.appendingPathComponent("folder", isDirectory: true)
        try FileManager.default.createDirectory(at: folderURL, withIntermediateDirectories: true)

        model.attachFiles(from: [goodURL, folderURL], to: task.id)
        XCTAssertEqual(model.attachments(for: task.id).map(\.filename), ["notes.md"])
        XCTAssertNotNil(model.errorMessage)
    }

    @MainActor func testInMemoryStoreRejectsAttachments() async throws {
        let store = try ProjectStore.open(path: ":memory:")
        let project = try store.createProject(name: "Memory")
        let todo = try XCTUnwrap(store.lanes(projectId: project.id).first { $0.status == .todo })
        let task = try store.createTask(laneId: todo.id, title: "Task", atTop: false)
        let suite = "OpenBoard-attachments-mem-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = AppModel(store: store, storePath: ":memory:", defaults: defaults)

        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("openboard-mem-attach-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let fileURL = dir.appendingPathComponent("a.txt")
        try Data("x".utf8).write(to: fileURL)

        XCTAssertNil(model.attachFile(at: fileURL, to: task.id))
        XCTAssertNotNil(model.errorMessage)
        if case .unavailable = model.attachmentLocation(id: "missing-id") {
            // expected
        } else {
            XCTFail("Expected .unavailable for in-memory store")
        }
    }

    @MainActor func testClipboardPNGDataExtraction() throws {
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("OpenBoard-paste-test-\(UUID().uuidString)"))
        defer { pasteboard.releaseGlobally() }

        let image = NSImage(size: NSSize(width: 8, height: 8))
        image.lockFocus()
        NSColor.systemBlue.setFill()
        NSBezierPath(rect: NSRect(x: 0, y: 0, width: 8, height: 8)).fill()
        image.unlockFocus()
        let tiff = try XCTUnwrap(image.tiffRepresentation)
        let rep = try XCTUnwrap(NSBitmapImageRep(data: tiff))
        let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))

        // Raw PNG image returns PNG bytes.
        pasteboard.clearContents()
        pasteboard.setData(png, forType: .png)
        XCTAssertEqual(MarkdownTextView.clipboardPNGData(from: pasteboard), png)

        // TIFF-only image converts to PNG bytes.
        pasteboard.clearContents()
        pasteboard.setData(tiff, forType: .tiff)
        let converted = try XCTUnwrap(MarkdownTextView.clipboardPNGData(from: pasteboard))
        XCTAssertEqual(converted.prefix(8), Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]))

        // Text alongside image does not hijack text paste.
        pasteboard.clearContents()
        pasteboard.setString("caption", forType: .string)
        pasteboard.setData(png, forType: .png)
        XCTAssertNil(MarkdownTextView.clipboardPNGData(from: pasteboard))

        // File URL alongside image does not hijack file paste.
        pasteboard.clearContents()
        pasteboard.setData(URL(fileURLWithPath: "/tmp/file.png").dataRepresentation, forType: .fileURL)
        pasteboard.setData(png, forType: .png)
        XCTAssertNil(MarkdownTextView.clipboardPNGData(from: pasteboard))
    }

    @MainActor func testPaletteIncludesAttachCommandOnlyWithSelectedTask() async throws {
        let (model, _, task, _, cleanup) = try makeDiskModel()
        defer { cleanup() }

        XCTAssertFalse(PaletteCommand.available(in: model).contains { $0.id == "task-attach-file" })
        model.selectedTaskID = task.id
        let command = PaletteCommand.available(in: model).first { $0.id == "task-attach-file" }
        XCTAssertEqual(command?.shortcut, "⇧⌘A")
    }
}
