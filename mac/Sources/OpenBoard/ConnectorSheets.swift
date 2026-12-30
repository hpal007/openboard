import AppKit
import OpenBoardCore
import SwiftUI

/// What a connector asks for, before it's added: who made it and every permission, new ones marked.
struct AddConnectorSheet: View {
    let pending: PendingConnector
    let add: () -> Void
    let cancel: () -> Void

    private var proposal: ConnectorProposal { pending.proposal }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                Image(systemName: "puzzlepiece.extension")
                    .font(.system(size: 28))
                    .foregroundStyle(.tint)
                VStack(alignment: .leading, spacing: 2) {
                    Text(proposal.installedVersion == nil ? String(localized: "Add \(proposal.name)?") : String(localized: "Update \(proposal.name)?"))
                        .font(.headline)
                    Text(byline)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            Text(proposal.installedVersion == nil ? String(localized: "It will be able to:") : String(localized: "It keeps its settings. It will be able to:"))
                .font(.callout)
            VStack(alignment: .leading, spacing: 6) {
                ForEach(proposal.permissions, id: \.name) { permission in
                    HStack(spacing: 8) {
                        Image(systemName: permission.isNew ? "plus.circle.fill" : "checkmark.circle")
                            .foregroundStyle(permission.isNew ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                        Text(permission.means)
                        if permission.isNew && proposal.installedVersion != nil {
                            Text("New")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.tint)
                        }
                    }
                }
            }
            Text("It runs as a program on this Mac, as you. Add connectors only from people you trust.")
                .font(.caption)
                .foregroundStyle(.secondary)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel, action: cancel)
                    .keyboardShortcut(.cancelAction)
                Button(proposal.installedVersion == nil ? "Add Connector" : "Update", action: add)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 420)
    }

    private var byline: String {
        var parts = ["Version \(proposal.version)"]
        if let installed = proposal.installedVersion { parts[0] = "Version \(installed) → \(proposal.version)" }
        if !proposal.author.isEmpty { parts.append("by \(proposal.author)") }
        return parts.joined(separator: " ")
    }
}

/// How often or when a scheduled connector runs: its own pace, a slower one, or a cron line of the
/// person's own (Custom…), with when it runs next.
struct EveryPicker: View {
    let model: AppModel
    let connector: ConnectorInfo
    @ViewState private var isCustom = false
    @ViewState private var draft: String?
    @ViewState private var refused: String?

    private static let custom = "custom"
    private static let paces: [(String, UInt64, String)] = [
        ("1m", 60, String(localized: "Every minute")), ("5m", 300, String(localized: "Every 5 minutes")), ("15m", 900, String(localized: "Every 15 minutes")),
        ("30m", 1800, String(localized: "Every 30 minutes")), ("1h", 3600, String(localized: "Every hour")), ("6h", 21_600, String(localized: "Every 6 hours")),
        ("1d", 86_400, String(localized: "Every day")),
    ]

    private var choices: [(String, String)] {
        var choices = Self.paces.filter { $0.1 >= connector.fastestSeconds }.map { ($0.0, $0.2) }
        if !choices.contains(where: { $0.0 == connector.fastest }), !connector.fastest.isEmpty {
            choices.insert((connector.fastest, String(localized: "As often as it allows (\(connector.fastest))")), at: 0)
        }
        return choices
    }

    private var showsCustom: Bool {
        isCustom || !choices.contains { $0.0 == connector.every }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Picker("How often", selection: Binding(
                get: { showsCustom ? Self.custom : connector.every },
                set: { pace in
                    refused = nil
                    if pace == Self.custom {
                        isCustom = true
                    } else {
                        isCustom = false
                        draft = nil
                        refused = model.setConnectorEvery(connector, pace == connector.fastest ? nil : pace)
                    }
                }
            )) {
                ForEach(choices, id: \.0) { Text($0.1).tag($0.0) }
                Divider()
                Text("Custom…").tag(Self.custom)
            }
            if showsCustom {
                LabeledContent("Schedule") {
                    VStack(alignment: .leading, spacing: 4) {
                        TextField("Schedule", text: Binding(get: { draft ?? connector.every }, set: { draft = $0 }),
                                  prompt: Text("0 9 * * 1-5 or 2h"))
                            .labelsHidden()
                            .textFieldStyle(.roundedBorder)
                            .font(.body.monospaced())
                            .onSubmit(commit)
                        if let refused {
                            Label(refused, systemImage: "exclamationmark.circle.fill")
                                .font(.caption)
                                .foregroundStyle(.red)
                                .fixedSize(horizontal: false, vertical: true)
                        } else {
                            Text("A duration (30m, 2h) or a cron line in local time: minute, hour, day, month, weekday, like 0 9 * * 1-5 for weekdays at 9, or @daily.")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .multilineTextAlignment(.leading)
                    .frame(width: ConnectorInput.width, alignment: .leading)
                }
            } else if let refused {
                Label(refused, systemImage: "exclamationmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(.red)
            }
            if let next = connector.nextRun {
                Text("Next run \(Self.when(next))")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func commit() {
        guard let draft else { return }
        let text = draft.trimmingCharacters(in: .whitespaces)
        refused = model.setConnectorEvery(connector, text.isEmpty || text == connector.fastest ? nil : text)
        if refused == nil { self.draft = nil }
    }

    static func when(_ millis: Int64) -> String {
        let date = Date(timeIntervalSince1970: Double(millis) / 1000)
        if date.timeIntervalSinceNow < 60 { return "now" }
        return date.formatted(.relative(presentation: .named)) + ", " + date.formatted(date: .abbreviated, time: .shortened)
    }
}

struct ConnectorLogSheet: View {
    let name: String
    let text: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                Text(text.isEmpty ? String(localized: "Nothing logged yet.") : text)
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
            }
            .defaultScrollAnchor(.bottom)
            Divider()
            HStack {
                Text("\(name) log")
                    .foregroundStyle(.secondary)
                Spacer()
                Button("Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(text, forType: .string)
                }
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
            .padding(12)
        }
        .frame(width: 640, height: 420)
    }
}
