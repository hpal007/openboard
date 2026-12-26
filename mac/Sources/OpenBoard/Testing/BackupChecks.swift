#if TEST_TOOLS
import AppKit
import OpenBoardCore

/// Backups in snapshot runs, on the /tmp store: an attached file is copied beside the backup only when
/// the setting is on, and comes back when the backup is imported after its work item is deleted.
/// Logs `BACKUP` lines.
extension SnapshotRunner {
    static func checkBackups(model: AppModel) async {
        let folder = Backups.folder(for: model.storePath)
        let source = folder.deletingLastPathComponent().appending(path: "backup-check.txt")
        guard let project = model.projects.first,
              let lane = try? model.store.lanes(projectId: project.id).first,
              let task = try? model.store.createTask(laneId: lane.id, title: "Backup check", atTop: false),
              (try? "attached".write(to: source, atomically: true, encoding: .utf8)) != nil,
              let file = model.attachFile(at: source, to: task.id) else {
            check(false, "BACKUP could not attach a file: \(model.errorMessage ?? "-")")
            return
        }
        let copy = folder.appending(path: "attachments/\(file.storageKey)")

        model.defaults.set(false, forKey: SettingKey.backUpAttachments)
        Backups.backUp(model: model)
        try? await Task.sleep(for: .milliseconds(500))
        check(!FileManager.default.fileExists(atPath: copy.path), "BACKUP attachments off -> file not copied")
        model.defaults.removeObject(forKey: SettingKey.backUpAttachments)
        Backups.backUp(model: model)
        try? await Task.sleep(for: .milliseconds(500))
        check(FileManager.default.fileExists(atPath: copy.path), "BACKUP attachments on, the default -> file copied")

        model.deleteTask(task)
        let backups = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        if let newest = backups.filter({ $0.pathExtension == "json" }).max(by: { $0.path < $1.path }),
           let json = try? String(contentsOf: newest, encoding: .utf8) {
            _ = model.importJSON(json, mode: .merge)
            let copies = model.restoreAttachments(importedFrom: newest)
            var text: String?
            if case .available(let url) = model.attachmentLocation(id: file.id) {
                text = try? String(contentsOf: url, encoding: .utf8)
            }
            check(text == "attached", "BACKUP deleted, then imported -> restored \(copies?.copied ?? 0), reads '\(text ?? "-")'")
        } else {
            check(false, "BACKUP no backup file")
        }
        model.deleteTask(task)
    }

    /// The ⓘ in Settings > Data opens its tip on a click and when the pointer rests on it, and closes it
    /// on a second click and when the pointer leaves, fading both ways. Logs `TIP` lines and saves `settings-tip-light/dark.png` and
    /// `settings-tip-row-light/dark.png`;
    /// `APP_SNAPSHOT_TIP=1` runs only this.
    static func checkInfoTip(model: AppModel, window: NSWindow, output: URL) async {
        guard let settings = NSApp.windows.first(where: { $0 !== window && $0.isVisible && $0.canBecomeKey }) else {
            check(false, "TIP no settings window")
            return
        }
        model.defaults.set(SettingsTab.data.rawValue, forKey: SettingKey.settingsTab)
        settings.makeKeyAndOrderFront(nil)
        try? await Task.sleep(for: .milliseconds(700))
        // The popover's anchor, a plain view the size of the icon.
        guard let icon = views(in: settings.contentView, of: NSView.self)
            .first(where: { type(of: $0) == NSView.self && (8...24).contains($0.frame.width) && (8...24).contains($0.frame.height) })
        else {
            check(false, "TIP no icon")
            return
        }
        let center = icon.convert(NSPoint(x: icon.bounds.midX, y: icon.bounds.midY), to: nil)
        let elsewhere = NSPoint(x: center.x, y: center.y - 200)
        func post(_ type: NSEvent.EventType, at point: NSPoint) {
            guard let event = NSEvent.mouseEvent(
                with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: settings.windowNumber, context: nil, eventNumber: 0, clickCount: type == .mouseMoved ? 0 : 1,
                pressure: type == .leftMouseDown ? 1 : 0
            ) else { return }
            NSApp.postEvent(event, atStart: false)
        }
        func tip() -> NSWindow? {
            NSApp.windows.first { $0.isVisible && String(describing: type(of: $0)).contains("Popover") }
        }
        /// Whether the tip passes through partly clear on its way in or out, without changing size.
        /// Clear ones don't count: AppKit lays a popover out in its first moment.
        func fades() async -> Bool {
            var partly = false
            var sizes = Set<CGFloat>()
            for _ in 0..<70 {
                if let tip = tip(), tip.alphaValue > 0 {
                    partly = partly || (0.05...0.95).contains(tip.alphaValue)
                    sizes.insert(tip.frame.width)
                }
                try? await Task.sleep(for: .milliseconds(10))
            }
            return partly && sizes.count == 1
        }
        for (mode, appearance) in modes {
            NSApp.appearance = NSAppearance(named: appearance)
            try? await Task.sleep(for: .milliseconds(300))
            capture(settings, to: output.appending(path: "settings-tip-row-\(mode).png"))
            post(.mouseMoved, at: elsewhere)
            try? await Task.sleep(for: .milliseconds(400))
            post(.mouseMoved, at: center)
            post(.leftMouseDown, at: center)
            post(.leftMouseUp, at: center)
            let fadesIn = await fades()
            check(tip()?.alphaValue == 1 && fadesIn, "TIP click (\(mode)) -> open \(tip() != nil), fades \(fadesIn), \(tip().map { "\(Int($0.frame.width)) x \(Int($0.frame.height))" } ?? "-")")
            if let tip = tip() { capture(tip, to: output.appending(path: "settings-tip-\(mode).png")) }
            post(.leftMouseDown, at: center)
            post(.leftMouseUp, at: center)
            let fadesOut = await fades()
            check(tip() == nil && fadesOut, "TIP second click (\(mode)) -> open \(tip() != nil), fades \(fadesOut)")
        }
        NSApp.appearance = NSAppearance(named: .aqua)
        post(.mouseMoved, at: elsewhere)
        try? await Task.sleep(for: .milliseconds(400))
        post(.mouseMoved, at: center)
        try? await Task.sleep(for: .milliseconds(900))
        let hovered = tip() != nil
        post(.mouseMoved, at: elsewhere)
        try? await Task.sleep(for: .milliseconds(900))
        check(hovered && tip() == nil, "TIP pointer on it -> open \(hovered), off it -> open \(tip() != nil)")
        // Off and on again while it fades out: it comes back rather than closing.
        post(.mouseMoved, at: center)
        try? await Task.sleep(for: .milliseconds(900))
        post(.leftMouseDown, at: center)
        post(.leftMouseUp, at: center)
        try? await Task.sleep(for: .milliseconds(60))
        post(.leftMouseDown, at: center)
        post(.leftMouseUp, at: center)
        try? await Task.sleep(for: .milliseconds(600))
        check(tip()?.alphaValue == 1, "TIP clicked twice while open -> open \(tip() != nil)")
        post(.leftMouseDown, at: elsewhere)
        post(.leftMouseUp, at: elsewhere)
        try? await Task.sleep(for: .milliseconds(600))
        check(tip() == nil, "TIP click elsewhere -> open \(tip() != nil)")
    }
}
#endif
