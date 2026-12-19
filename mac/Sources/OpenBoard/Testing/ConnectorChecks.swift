#if TEST_TOOLS
import AppKit
import OpenBoardCore

/// Connectors in snapshot runs: installs the sample connectors (`APP_CONNECTOR_SAMPLES`, the repo's
/// `samples/connector`) in the /tmp store, sets one up for the first project and leaves the other
/// missing its secrets, so Settings, Project Settings, the bottom bar, and the task panel show them.
/// Logs `CONNECTORS` lines.
extension SnapshotRunner {
    static func setUpConnectors(model: AppModel, window: NSWindow, output: URL) async {
        guard let samples = ProcessInfo.processInfo.environment["APP_CONNECTOR_SAMPLES"] else {
            log("CONNECTORS skipped: no APP_CONNECTOR_SAMPLES")
            return
        }
        let folder = URL(fileURLWithPath: samples, isDirectory: true)
        guard let project = model.projects.first,
              let proposal = model.inspectConnector(at: folder.appending(path: "inbox")),
              let inbox = model.addConnector(at: folder.appending(path: "inbox")),
              let s3 = model.addConnector(at: folder.appending(path: "s3")) else {
            fail("CONNECTORS could not add the samples: \(model.errorMessage ?? "-")")
            return
        }
        log("CONNECTORS proposal \(proposal.id) permissions \(proposal.permissions.map(\.name).joined(separator: ","))")

        let file = URL(fileURLWithPath: NSTemporaryDirectory()).appending(path: "openboard-snap-inbox.txt")
        try? "".write(to: file, atomically: true, encoding: .utf8)
        // Its settings are all its own, in Settings › Connectors; Project Settings doesn't list it.
        let refusedRelative = model.setConnectorValue(inbox, key: "file", json: "\"inbox.txt\"")
        let refusedPath = model.setConnectorValue(inbox, key: "file", json: "\"\(file.path)\"")
        let refusedProject = model.setConnectorValue(inbox, key: "project", json: "\"\(project.key)\"")
        model.setConnectorEnabled(inbox, true)
        let on = model.connector(withID: "inbox")
        log("CONNECTORS inbox on for \(project.key): \(on?.enabled == true), file saved \(refusedPath == nil), relative path refused \(refusedRelative != nil), project settings \(on?.projectSettings.count ?? -1)")
        if on?.enabled != true || refusedPath != nil || refusedProject != nil || refusedRelative == nil || on?.projectSettings.isEmpty != true {
            fail("CONNECTORS inbox settings not saved, or listed per project")
        }

        // S3 can't be turned on while it lacks settings. Set up and on (aimed at a closed local port,
        // so a run never leaves the machine), then its passphrase removed: it needs a look.
        model.setConnectorEnabled(s3, true)
        let refusedOn = model.connector(withID: "s3")?.enabled == false
        model.errorMessage = nil
        for (key, value) in [("endpoint", "http://127.0.0.1:9"), ("bucket", "boards"), ("access_key", "snapshot"),
                             ("secret_key", "snapshot-secret"), ("passphrase", "snapshot-passphrase")] {
            _ = model.setConnectorValue(s3, key: key, json: "\"\(value)\"")
        }
        model.setConnectorEnabled(s3, true)
        _ = model.setConnectorValue(s3, key: "passphrase", json: nil)
        log("CONNECTORS s3 refused on while missing settings \(refusedOn)")
        if !refusedOn { fail("CONNECTORS s3 turned on without its settings") }
        let s3Now = model.connector(withID: "s3")
        log("CONNECTORS s3 attention '\(s3Now?.attention ?? "-")' secret saved \(s3Now?.value("secret_key")?.secretSaved == true) shown \(s3Now?.value("secret_key")?.valueJson ?? "nil")")
        if s3Now?.attention.isEmpty != false { fail("CONNECTORS s3 should need attention") }
        if s3Now?.value("secret_key")?.valueJson != nil { fail("CONNECTORS a secret's value reached the app") }

        // Project Settings, scrolled to the connector's section.
        model.projectBeingEdited = project
        try? await Task.sleep(for: .milliseconds(900))
        if let sheet = window.attachedSheet {
            for (mode, appearance) in modes {
                NSApp.appearance = NSAppearance(named: appearance)
                for scroll in views(in: sheet.contentView, of: NSScrollView.self) {
                    if let document = scroll.documentView {
                        let target = NSPoint(x: 0, y: max(0, document.frame.height * 0.55))
                        document.scroll(target)
                    }
                }
                try? await Task.sleep(for: .milliseconds(500))
                capture(sheet, to: output.appending(path: "project-connectors-\(mode).png"))
            }
        } else {
            fail("CONNECTORS no Project Settings sheet")
        }
        model.projectBeingEdited = nil
        try? await Task.sleep(for: .milliseconds(500))

        // A cron line of the person's own: refused when it runs more often than the manifest allows.
        let tooOften = model.setConnectorEvery(s3, "* * * * 1-5")
        let refusedBadLine = model.setConnectorEvery(s3, "0 25 * * *")
        let weekdays = model.setConnectorEvery(s3, "0 9 * * 1-5")
        let every = model.connector(withID: "s3")?.every ?? "-"
        log("CONNECTORS cron: every minute refused \(tooOften != nil && s3.fastestSeconds > 60 || tooOften == nil), bad hour refused '\(refusedBadLine ?? "-")', weekdays at 9 taken \(weekdays == nil) -> \(every)")
        if refusedBadLine == nil || weekdays != nil || every != "0 9 * * 1-5" { fail("CONNECTORS cron schedule not saved") }

        let found = SettingEntry.matching("bucket").contains { $0.id == SettingEntry.connectorID("s3", "bucket") }
        log("CONNECTORS settings search 'bucket' finds the s3 field \(found)")
        if !found { fail("CONNECTORS search misses connector fields") }

        // A link chip and a synced History entry on the first work item.
        if let task = model.tasks.first(where: { $0.projectId == project.id }) {
            _ = model.attempt {
                try model.store.connectTask(taskId: task.id, connector: "github", outsideId: "acme/web#24",
                                            url: "https://github.com/acme/web/issues/24")
            }
            model.reload()
            model.selectedTaskID = task.id
            try? await Task.sleep(for: .milliseconds(500))
            log("CONNECTORS links on \(task.id): \(model.outsideLinks(of: task).count)")
            for (mode, appearance) in modes {
                NSApp.appearance = NSAppearance(named: appearance)
                try? await Task.sleep(for: .milliseconds(500))
                capture(window, to: output.appending(path: "connector-links-\(mode).png"))
            }
            model.selectedTaskID = nil
        }

        await checkQuestion(model: model, window: window, output: output)

        // Reset…: back to just added. Settings, secrets, schedule, and what it kept in the store go.
        _ = model.attempt { try model.store.setConnectorState(connector: "s3", set: ["base_sent": "true"], unset: [], clear: false) }
        await model.resetConnector(s3)
        let reset = model.connector(withID: "s3")
        let kept = (try? model.store.connectorState(connector: "s3")) ?? ["?": "?"]
        log("CONNECTORS reset: off \(reset?.enabled == false), missing \(reset?.missing.count ?? -1), every '\(reset?.every ?? "-")', kept \(kept.count)")
        if reset?.enabled != false || reset?.missing.isEmpty != false || reset?.every == "0 9 * * 1-5" || !kept.isEmpty {
            fail("CONNECTORS reset left something behind")
        }
    }

    /// A connector that asks: its question shows over the window, and a choice runs its action.
    private static func checkQuestion(model: AppModel, window: NSWindow, output: URL) async {
        let folder = URL(fileURLWithPath: NSTemporaryDirectory()).appending(path: "openboard-snap-asker")
        try? FileManager.default.removeItem(at: folder)
        try? FileManager.default.createDirectory(at: folder.appending(path: "bin"), withIntermediateDirectories: true)
        let manifest = """
        {"id": "asker", "name": "Asker", "version": "0.1.0", "run": {"macos": "bin/run", "linux": "bin/run"},
         "mode": "manual", "permissions": ["read"],
         "actions": [{"id": "ask", "label": "Ask", "hidden": true}, {"id": "send", "label": "Send", "hidden": true}, {"id": "discard", "label": "Discard", "hidden": true}],
         "contract": 1}
        """
        let message = "While S3 Sync wasn’t syncing here, 3 changes were made on this Mac:\\n  • Deleted project Website (WEB)\\n  • Home (HOME): 2 work items changed\\n\\nSend them, and your other devices (MacBook Pro) get them too: Website is deleted there as well.\\nDiscard them, and this Mac takes the shared board back: Website comes back here. They stay in History."
        let script = """
        #!/bin/sh
        cat > /dev/null
        if [ "$2" = "ask" ]; then
          echo '{"status": "Waiting for you: 3 changes made here were never synced"}'
          printf '%s\\n' '{"question": {"title": "This Mac has changes that were never synced", "message": "\(message)", "choices": [{"action": "discard", "label": "Discard on This Mac"}, {"action": "send", "label": "Send to Other Devices", "destructive": true}]}}'
          exit 0
        fi
        echo "{\\"status\\": \\"Answered $2\\"}"
        """
        try? manifest.write(to: folder.appending(path: "connector.json"), atomically: true, encoding: .utf8)
        let program = folder.appending(path: "bin/run")
        try? script.write(to: program, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: program.path)
        guard model.addConnector(at: folder) != nil else {
            fail("QUESTION could not add the asking connector: \(model.errorMessage ?? "-")")
            return
        }
        // An action that asks, standing in for a run (snapshot runs may not run the scheduler).
        let hub = model.connectorHub
        let asked = await Task.detached { Result { try hub.runAction(id: "asker", action: "ask", input: nil) } }.value
        if case .failure(let error) = asked { log("QUESTION ask failed: \(error.userMessage)") }
        model.errorMessage = nil
        for _ in 0..<40 where model.connectorAsking == nil {
            try? await Task.sleep(for: .milliseconds(150))
            model.reloadConnectors()
        }
        let asking = model.connectorAsking
        log("QUESTION shown over the window: \(asking?.id ?? "nothing"), choices \(asking?.question?.choices.map(\.label) ?? [])")
        if asking?.id != "asker" { fail("QUESTION not shown over the window") }
        for (mode, appearance) in modes {
            NSApp.appearance = NSAppearance(named: appearance)
            try? await Task.sleep(for: .milliseconds(600))
            capture(window.attachedSheet ?? window, to: output.appending(path: "connector-question-\(mode).png"))
        }
        NSApp.appearance = NSAppearance(named: .aqua)
        // Decide Later: not shown again; its row still has it.
        if let asking { model.putOffQuestion(asking) }
        model.connectorAsking = nil
        model.reloadConnectors()
        log("QUESTION after Decide Later: shown \(model.connectorAsking != nil), row keeps it \(model.connector(withID: "asker")?.question != nil)")
        if model.connectorAsking != nil { fail("QUESTION came back after Decide Later") }
        if let pending = model.connector(withID: "asker"), let choice = pending.question?.choices.first {
            await model.answerConnector(pending, choice: choice)
        }
        let answered = model.connector(withID: "asker")
        log("QUESTION answered: status '\(answered?.lastRun?.status ?? "-")', question left \(answered?.question != nil)")
        if answered?.question != nil || answered?.lastRun?.status != "Answered discard" { fail("QUESTION choice didn't run its action") }
        if let answered { await model.removeConnector(answered) }
    }

    private static func fail(_ line: String) {
        failures += 1
        log("FAIL " + line)
    }
}
#endif
