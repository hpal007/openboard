import AppKit
import OpenBoardCore
import SwiftUI

/// Connectors: adding and removing them, their settings, and running them. The rules live in the
/// core (`ConnectorHub`); questions that can take a while (Validate, a menu's options, an
/// action) run off the main thread.
extension AppModel {
    /// Connectors that need a look: a failed run or a missing setting.
    var connectorsNeedingAttention: [ConnectorInfo] {
        connectors.filter { !$0.attention.isEmpty }
    }

    func connector(withID id: String) -> ConnectorInfo? {
        connectors.first { $0.id == id }
    }

    /// What adding the connector in `folder` would do, to show before asking.
    func inspectConnector(at folder: URL) -> ConnectorProposal? {
        attempt { try connectorHub.inspect(folder: folder.path) }
    }

    @discardableResult
    func addConnector(at folder: URL) -> ConnectorInfo? {
        defer { reloadConnectors() }
        return attempt { try connectorHub.add(folder: folder.path) }
    }

    /// Off the main thread: a connector that tidies up outside OpenBoard first (`onRemove`) can take
    /// up to 30 seconds. It's removed even when tidying up fails; that shows as the error.
    func removeConnector(_ connector: ConnectorInfo) async {
        let hub = connectorHub, id = connector.id
        report(connector, done: String(localized: "removed"), await Task.detached { Result { try hub.remove(id: id) } }.value)
    }

    /// Back to just added: settings, secrets, and what it keeps on this Mac go, and it's off. Off the
    /// main thread, as `removeConnector`.
    func resetConnector(_ connector: ConnectorInfo) async {
        let hub = connectorHub, id = connector.id
        report(connector, done: String(localized: "reset"), await Task.detached { Result { try hub.reset(id: id) } }.value)
    }

    private func report(_ connector: ConnectorInfo, done: String, _ result: Result<String, Error>) {
        switch result {
        case .success(let untidy) where !untidy.isEmpty:
            errorMessage = String(localized: "\(connector.name) was \(done), but it couldn't tidy up outside OpenBoard: \(untidy)")
        case .success:
            break
        case .failure(let error):
            errorMessage = error.userMessage
        }
        reloadConnectors()
    }

    /// Saves a setting at once, like the rest of Settings. `json` nil clears it. Returns whether it
    /// was taken; a refusal (a number out of range, a pattern) comes back as the message.
    @discardableResult
    func setConnectorValue(_ connector: ConnectorInfo, key: String, json: String?, projectID: String? = nil) -> String? {
        defer { reloadConnectors() }
        do {
            try connectorHub.setValue(id: connector.id, key: key, valueJson: json, projectId: projectID)
            return nil
        } catch {
            return error.userMessage
        }
    }

    func setConnectorEnabled(_ connector: ConnectorInfo, _ enabled: Bool, projectID: String? = nil) {
        attempt { try connectorHub.setEnabled(id: connector.id, enabled: enabled, projectId: projectID) }
        reloadConnectors()
    }

    /// A pace or a cron line of the person's own. Returns why it was refused, to show under it.
    @discardableResult
    func setConnectorEvery(_ connector: ConnectorInfo, _ every: String?) -> String? {
        defer { reloadConnectors() }
        do {
            try connectorHub.setEvery(id: connector.id, every: every)
            return nil
        } catch {
            return error.userMessage
        }
    }

    func connectorProject(_ connector: ConnectorInfo, projectID: String) -> ConnectorProjectInfo? {
        try? connectorHub.project(id: connector.id, projectId: projectID)
    }

    func runConnector(_ connector: ConnectorInfo) {
        attempt { try connectorHub.runNow(id: connector.id) }
        reloadConnectors()
    }

    func stopConnector(_ connector: ConnectorInfo) {
        connectorHub.stopRun(id: connector.id)
        reloadConnectors()
    }

    /// Runs every connector that's on, now.
    func runAllConnectors() {
        let ready = connectors.filter { ($0.enabled || !$0.projects.isEmpty) && $0.missing.isEmpty && !$0.running }
        for connector in ready {
            attempt { try connectorHub.runNow(id: connector.id) }
        }
        reloadConnectors()
    }

    func connectorLog(_ connector: ConnectorInfo) -> String {
        (try? connectorHub.log(id: connector.id)) ?? ""
    }

    /// Validate, off the main thread.
    func testConnector(_ connector: ConnectorInfo) async -> ConnectorAnswer {
        let hub = connectorHub, id = connector.id
        let result = await Task.detached { Result { try hub.check(id: id) } }.value
        let answer: ConnectorAnswer
        switch result {
        case .success(let answered): answer = answered
        case .failure(let error): answer = ConnectorAnswer(ok: false, message: error.userMessage, setting: "")
        }
        reloadConnectors()
        return answer
    }

    /// The choices of an `options_from` menu, off the main thread.
    func connectorOptions(_ connector: ConnectorInfo, name: String) async throws -> [ConnectorOption] {
        let hub = connectorHub, id = connector.id
        return try await Task.detached { try hub.options(id: id, name: name) }.value
    }

    /// One of its actions, with the chosen file or folder, off the main thread.
    func runConnectorAction(_ connector: ConnectorInfo, action: ConnectorActionInfo, input: URL?) async -> ConnectorAnswer {
        let hub = connectorHub, id = connector.id, actionID = action.id, path = input?.path
        let result = await Task.detached { Result { try hub.runAction(id: id, action: actionID, input: path) } }.value
        let answer: ConnectorAnswer
        switch result {
        case .success(let answered): answer = answered
        case .failure(let error): answer = ConnectorAnswer(ok: false, message: error.userMessage, setting: "")
        }
        reloadConnectors()
        return answer
    }

    // MARK: Questions

    /// Shows a connector's question over the window when nothing else is open and it wasn't put off.
    func offerConnectorQuestion() {
        guard !isPresentingSomething else { return }
        connectorAsking = connectors.first { connector in
            guard let question = connector.question, !connector.running else { return false }
            return !putOffQuestions.contains(Self.questionKey(connector.id, question))
        }
    }

    /// Decide Later: it isn't shown over the window again until it changes or the app restarts; its
    /// row in Settings › Connectors still has it.
    func putOffQuestion(_ connector: ConnectorInfo) {
        if let question = connector.question {
            putOffQuestions.insert(Self.questionKey(connector.id, question))
        }
    }

    /// Runs the action behind a choice, off the main thread (it can take a while, like a sync).
    func answerConnector(_ connector: ConnectorInfo, choice: ConnectorChoice) async {
        let hub = connectorHub, id = connector.id, action = choice.action
        let result = await Task.detached { Result { try hub.runAction(id: id, action: action, input: nil) } }.value
        switch result {
        case .success(let answer) where !answer.ok: errorMessage = answer.message
        case .success: break
        case .failure(let error): errorMessage = error.userMessage
        }
        reloadConnectors()
    }

    private static func questionKey(_ id: String, _ question: ConnectorQuestion) -> String {
        [id, question.title, question.message].joined(separator: "\n")
    }

    /// Opens Settings on the Connectors pane.
    func showConnectors() {
        defaults.set(SettingsTab.connectors.rawValue, forKey: SettingKey.settingsTab)
        revealedSetting = SettingEntry.paneID(.connectors)
        // The app menu's Settings… item; SwiftUI offers no call to open the window from a model.
        let item = NSApp.mainMenu?.items.first?.submenu?.items.first { $0.keyEquivalent == "," }
        if let item, let action = item.action {
            NSApp.sendAction(action, to: item.target, from: item)
        }
    }

    // MARK: Outside links and History

    func outsideLinks(of task: TaskItem) -> [OutsideLink] {
        _ = storeRevision
        return (try? store.outsideLinks(taskId: task.id, connector: nil)) ?? []
    }

    /// Sets back what a History entry set, as a new edit every device takes.
    func restore(_ change: TaskChange) {
        attempt { try store.restoreChange(change: "t\(change.seq)") }
        reload()
    }
}

extension ConnectorInfo {
    /// What the row says under the name: running now, why it needs a look, or how the last run went.
    var summary: String {
        if running { return liveStatus.isEmpty ? String(localized: "Running…") : liveStatus }
        if !attention.isEmpty { return attention }
        guard let run = lastRun else { return enabled || !projects.isEmpty ? String(localized: "Not run yet") : String(localized: "Off") }
        let when = Date(timeIntervalSince1970: Double(run.endedAt) / 1000).formatted(.relative(presentation: .named))
        return run.status.isEmpty ? String(localized: "Ran \(when)") : String(localized: "\(run.status) · \(when)")
    }

    var modeTitle: String {
        switch mode {
        case "schedule": every.isEmpty ? String(localized: "On a schedule") : (every.contains(" ") || every.hasPrefix("@") ? String(localized: "At \(every)") : String(localized: "Every \(every)"))
        case "always": String(localized: "Always running")
        case "on-change": String(localized: "When the board changes")
        default: String(localized: "When you run it")
        }
    }

    func value(_ key: String) -> ConnectorValue? {
        values.first { $0.key == key }
    }
}
