import Foundation

/// Daily JSON exports next to the data file, so a bad import or a slip of the mouse can be undone.
/// The attached files go beside them, once each for all backups (`back_up_attachments` in the core).
enum Backups {
    static let kept = 14

    static func folder(for storePath: String) -> URL {
        URL(fileURLWithPath: storePath).deletingLastPathComponent().appending(path: "Backups", directoryHint: .isDirectory)
    }

    static func lastBackup(in defaults: UserDefaults) -> Date? {
        let seconds = defaults.double(forKey: SettingKey.lastBackupAt)
        return seconds > 0 ? Date(timeIntervalSince1970: seconds) : nil
    }

    static func runIfDue(model: AppModel) {
        guard model.defaults.bool(forKey: SettingKey.automaticBackups) else { return }
        if let last = lastBackup(in: model.defaults), Date.now.timeIntervalSince(last) < 24 * 60 * 60 { return }
        backUp(model: model)
    }

    @discardableResult
    static func backUp(model: AppModel) -> Bool {
        guard let json = model.exportJSON() else { return false }
        let folder = folder(for: model.storePath)
        let stamp = Date.now.formatted(.iso8601.year().month().day().time(includingFractionalSeconds: false))
            .replacingOccurrences(of: ":", with: "-")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try json.write(to: folder.appending(path: "OpenBoard \(stamp).json"), atomically: true, encoding: .utf8)
            model.defaults.set(Date.now.timeIntervalSince1970, forKey: SettingKey.lastBackupAt)
            prune(folder)
            backUpAttachments(model: model)
            return true
        } catch {
            model.errorMessage = String(localized: "Backup failed: \(error.localizedDescription)")
            return false
        }
    }

    /// Off the main thread: the first time there may be gigabytes to copy.
    private static func backUpAttachments(model: AppModel) {
        let store = model.store
        let copying = model.defaults.bool(forKey: SettingKey.backUpAttachments)
        Task {
            let result = await Task.detached(priority: .utility) {
                Result { try store.backUpAttachments(copying: copying) }
            }.value
            if case .failure(let error) = result {
                model.errorMessage = String(localized: "Some attachments weren’t backed up: \(error.userMessage)")
            }
        }
    }

    private static func prune(_ folder: URL) {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        let backups = files.filter { $0.pathExtension == "json" }.sorted { $0.lastPathComponent > $1.lastPathComponent }
        for old in backups.dropFirst(kept) {
            try? FileManager.default.removeItem(at: old)
        }
    }
}
