import AppKit
import OpenBoardCore
import SwiftUI

/// Settings › Connectors: every installed connector as a row that folds open to its settings, how it
/// runs, Validate, its actions, Run Now, the log, Reset, and Remove. Add Connector… shows what a
/// connector asks for before adding it.
struct ConnectorsSettings: View {
    let model: AppModel?
    @ViewState private var proposal: PendingConnector?
    @ViewState private var expanded: Set<String> = []

    var body: some View {
        Form {
            if let model {
                if model.connectors.isEmpty {
                    Section {
                        ContentUnavailableView {
                            Label("No Connectors", systemImage: "puzzlepiece.extension")
                        } description: {
                            Text("Connectors keep OpenBoard in step with your other devices and the services you use. Add one from its folder.")
                        } actions: {
                            Button("Add Connector…") { choose(model) }
                        }
                    }
                } else {
                    ForEach(model.connectors, id: \.id) { connector in
                        Section {
                            ConnectorRow(model: model, connector: connector, isExpanded: Binding(
                                get: { expanded.contains(connector.id) },
                                set: { if $0 { expanded.insert(connector.id) } else { expanded.remove(connector.id) } }
                            ))
                        }
                    }
                    Section {
                        HStack {
                            if !model.runsConnectors {
                                Label("`openboard connector serve` runs them now.", systemImage: "terminal")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button("Run All") { model.runAllConnectors() }
                                .disabled(!model.runsConnectors)
                            Button("Add Connector…") { choose(model) }
                        }
                    } footer: {
                        Text("A connector is a program in a folder, with a connector.json that says what it asks for. It runs as you, with only the permissions you agreed to.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.leading)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            } else {
                Text("Your data could not be opened.")
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .sheet(item: $proposal) { pending in
            if let model {
                AddConnectorSheet(pending: pending) {
                    if let added = model.addConnector(at: pending.folder) { expanded.insert(added.id) }
                    proposal = nil
                } cancel: {
                    proposal = nil
                }
            }
        }
        .onAppear {
            // Rows that need a look open on their own.
            expanded.formUnion(model?.connectorsNeedingAttention.map(\.id) ?? [])
        }
        .onChange(of: model?.revealedSetting, initial: true) {
            // A search result for a connector's setting opens its row, so the highlight can show.
            guard let id = model?.revealedSetting, id.hasPrefix("connector.") else { return }
            let connector = id.split(separator: ".").dropFirst().first.map(String.init)
            if let connector { expanded.insert(connector) }
        }
    }

    private func choose(_ model: AppModel) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.message = String(localized: "Choose a connector's folder: the one with connector.json in it.")
        panel.prompt = String(localized: "Choose")
        guard panel.runModal() == .OK, let folder = panel.url,
              let found = model.inspectConnector(at: folder) else { return }
        proposal = PendingConnector(folder: folder, proposal: found)
    }
}

struct PendingConnector: Identifiable {
    let folder: URL
    let proposal: ConnectorProposal
    var id: String { proposal.id }
}

/// One connector: its name, how it's doing, and a switch; open, its settings and buttons.
private struct ConnectorRow: View {
    let model: AppModel
    let connector: ConnectorInfo
    @Binding var isExpanded: Bool
    @ViewState private var answer: ConnectorAnswer?
    @ViewState private var isTesting = false
    @ViewState private var isShowingLog = false
    @ViewState private var isShowingPermissions = false
    @ViewState private var isConfirmingRemove = false
    @ViewState private var isConfirmingReset = false
    @ViewState private var actionRunning: String?

    var body: some View {
        DisclosureGroup(isExpanded: $isExpanded) {
            ForEach(connector.settings, id: \.key) { field in
                ConnectorFieldRow(model: model, connector: connector, field: field, projectID: nil,
                                  value: connector.value(field.key), error: error(for: field.key))
                    .settingAnchor(id: SettingEntry.connectorID(connector.id, field.key))
            }
            if connector.mode == "schedule" {
                EveryPicker(model: model, connector: connector)
            }
            if !connector.projectSettings.isEmpty {
                LabeledContent("Projects") {
                    Text(projectsText)
                        .multilineTextAlignment(.trailing)
                        .foregroundStyle(.secondary)
                }
            }
            if let question = connector.question, !connector.running {
                VStack(alignment: .leading, spacing: 8) {
                    Label(question.title, systemImage: "questionmark.circle.fill")
                        .font(.callout.weight(.medium))
                        .foregroundStyle(.orange)
                    Text(question.message)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    HStack {
                        Spacer()
                        ForEach(question.choices, id: \.action) { choice in
                            Button(actionRunning == choice.action ? "\(choice.label)…" : choice.label,
                                   role: choice.destructive ? .destructive : nil) {
                                Task {
                                    actionRunning = choice.action
                                    await model.answerConnector(connector, choice: choice)
                                    actionRunning = nil
                                }
                            }
                            .disabled(actionRunning != nil)
                        }
                    }
                }
            }
            if let answer {
                Label(answer.message, systemImage: answer.ok ? "checkmark.circle.fill" : "xmark.octagon.fill")
                    .foregroundStyle(answer.ok ? AnyShapeStyle(.green) : AnyShapeStyle(.red))
                    .font(.callout)
            }
            buttons
        } label: {
            // A disclosure group opens only from its arrow; the rest of the row does it here.
            header
                .contentShape(.rect)
                .onTapGesture { withAnimation { isExpanded.toggle() } }
        }
        .sheet(isPresented: $isShowingLog) {
            ConnectorLogSheet(name: connector.name, text: model.connectorLog(connector))
        }
        .alert("What \(connector.name) can do", isPresented: $isShowingPermissions) {
            Button("OK") {}
        } message: {
            Text(connector.permissions.map(\.means).joined(separator: "\n"))
        }
        .confirmationDialog("Remove \(connector.name)?", isPresented: $isConfirmingRemove) {
            Button("Remove", role: .destructive) { Task { await model.removeConnector(connector) } }
        } message: {
            Text(String(localized: "Its settings and saved secrets on this Mac are deleted. Work items it made stay.") + tidyNote)
        }
        .confirmationDialog("Reset \(connector.name)?", isPresented: $isConfirmingReset) {
            Button("Reset", role: .destructive) {
                answer = nil
                Task { await model.resetConnector(connector) }
            }
        } message: {
            Text(String(localized: "Its settings, saved secrets, and what it keeps on this Mac (such as how far it has synced) are deleted, and it's turned off, as when it was just added. Work items stay.") + tidyNote)
        }
    }

    /// For a connector that tidies up outside OpenBoard first, like S3 Sync leaving the bucket's list.
    private var tidyNote: String {
        connector.onRemove && connector.missing.isEmpty ? String(localized: " It tidies up outside OpenBoard first, which can take a few seconds.") : ""
    }

    private var header: some View {
        HStack(spacing: 10) {
            Image(systemName: "puzzlepiece.extension.fill")
                .font(.system(size: 18))
                .foregroundStyle(.tint)
                .frame(width: 26)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(connector.name)
                        .font(.body.weight(.medium))
                    Text(connector.version)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    if !connector.attention.isEmpty {
                        Circle()
                            .fill(.orange)
                            .frame(width: 7, height: 7)
                            .help("Needs a look")
                    }
                }
                HStack(spacing: 6) {
                    if connector.running {
                        if let progress = connector.progress {
                            ProgressView(value: progress)
                                .frame(width: 60)
                        } else {
                            ProgressView()
                                .controlSize(.mini)
                        }
                    }
                    Text(connector.summary)
                        .lineLimit(1)
                        .foregroundStyle(connector.attention.isEmpty ? AnyShapeStyle(.secondary) : AnyShapeStyle(.orange))
                }
                .font(.caption)
            }
            Spacer()
            Toggle("On", isOn: Binding(
                get: { connector.enabled },
                set: { model.setConnectorEnabled(connector, $0) }
            ))
            .labelsHidden()
            .toggleStyle(.switch)
            .controlSize(.small)
            .help(connector.enabled ? "Turn \(connector.name) off" : "Turn \(connector.name) on (\(connector.modeTitle.insideSentence))")
        }
        .settingAnchor(id: SettingEntry.connectorID(connector.id, ""))
    }

    private var buttons: some View {
        HStack {
            if connector.check {
                Button(isTesting ? "Validating…" : "Validate") {
                    Task {
                        isTesting = true
                        answer = await model.testConnector(connector)
                        isTesting = false
                    }
                }
                .disabled(isTesting)
            }
            ForEach(connector.actions, id: \.id) { action in
                Button(actionRunning == action.id ? "\(action.label.replacingOccurrences(of: "…", with: ""))…" : action.label) {
                    run(action)
                }
                .disabled(actionRunning != nil || connector.running)
            }
            Spacer()
            if connector.running {
                Button("Stop") { model.stopConnector(connector) }
            } else {
                Button("Run Now") { model.runConnector(connector) }
                    .disabled(!connector.missing.isEmpty || !model.runsConnectors)
            }
            Menu {
                Button("Show Log") { isShowingLog = true }
                Button("Show Permissions…") { isShowingPermissions = true }
                Button("Show in Finder") {
                    NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: connector.folder)])
                }
                if let url = WebLink.url(connector.homepage) {
                    Button("Open Homepage") { NSWorkspace.shared.open(url) }
                }
                Divider()
                Button("Reset…", role: .destructive) { isConfirmingReset = true }
                Button("Remove…", role: .destructive) { isConfirmingRemove = true }
            } label: {
                Image(systemName: "ellipsis")
            }
            .menuIndicator(.hidden)
            .fixedSize()
            .help("More")
        }
    }

    /// An error for a field: from Validate, or from the last run.
    private func error(for key: String) -> String? {
        if let answer, !answer.ok, answer.setting == key { return answer.message }
        if let run = connector.lastRun, run.setting == key, !run.error.isEmpty { return run.error }
        return nil
    }

    private var projectsText: String {
        let names = connector.projects.compactMap { id in model.projects.first { $0.id == id }?.name }
        return names.isEmpty ? String(localized: "None yet: turn it on in Project Settings") : names.joined(separator: ", ")
    }

    private func run(_ action: ConnectorActionInfo) {
        var input: URL?
        if !action.input.isEmpty {
            let panel = NSOpenPanel()
            panel.canChooseDirectories = action.input == "folder"
            panel.canChooseFiles = action.input == "file"
            panel.allowsMultipleSelection = false
            panel.prompt = action.label.replacingOccurrences(of: "…", with: "")
            guard panel.runModal() == .OK, let url = panel.url else { return }
            input = url
        }
        Task {
            actionRunning = action.id
            answer = await model.runConnectorAction(connector, action: action, input: input)
            actionRunning = nil
        }
    }
}
