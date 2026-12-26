import AppKit
import OpenBoardCore
import UniformTypeIdentifiers

enum DataTransfer {
    static func exportFile(from model: AppModel) {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.nameFieldStringValue = "OpenBoard Export \(Day.today).json"
        guard panel.runModal() == .OK, let url = panel.url, let json = model.exportJSON() else { return }
        do {
            try json.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            model.errorMessage = error.localizedDescription
        }
    }

    /// One project, in the same file format, so it can be imported into another store.
    static func exportProject(_ project: Project, from model: AppModel) {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.nameFieldStringValue = "\(project.name) \(Day.today).json"
        guard panel.runModal() == .OK, let url = panel.url, let json = model.exportProjectJSON(project) else { return }
        do {
            try json.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            model.errorMessage = error.localizedDescription
        }
    }

    static func importFile(into model: AppModel) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }

        let json: String
        do {
            json = try String(contentsOf: url, encoding: .utf8)
        } catch {
            model.errorMessage = error.localizedDescription
            return
        }
        guard let mode = askImportMode(fileName: url.lastPathComponent),
              let summary = model.importJSON(json, mode: mode)
        else { return }

        let done = NSAlert()
        done.messageText = "Import Complete"
        done.informativeText = "Imported \(counted(summary.projects, "project")) and \(counted(summary.tasks, "task"))."
        if let missing = model.restoreAttachments(importedFrom: url)?.missing, missing > 0 {
            done.informativeText += " \(counted(missing, "attached file")) couldn’t be found."
        }
        done.runModal()
    }

    private static func askImportMode(fileName: String) -> ImportMode? {
        let alert = NSAlert()
        alert.messageText = "Import “\(fileName)”?"
        alert.informativeText = """
            Merge adds the file’s projects and tasks and updates the ones you already have. \
            Replace All deletes your current data first.
            """
        alert.addButton(withTitle: "Merge")
        alert.addButton(withTitle: "Replace All")
        alert.addButton(withTitle: "Cancel")
        alert.buttons[1].hasDestructiveAction = true
        return switch alert.runModal() {
        case .alertFirstButtonReturn: .merge
        case .alertSecondButtonReturn: .replace
        default: nil
        }
    }
}
