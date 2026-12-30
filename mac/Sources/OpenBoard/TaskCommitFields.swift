import AppKit
import SwiftUI
import OpenBoardCore

/// Shared by the inspector and create/edit sheet. Visibility is a local display preference;
/// hiding the date never changes the recorded commit or its Git timestamp.
struct TaskCommitFields: View {
    let model: AppModel
    let projectID: String
    @Binding var commitID: String?
    @Binding var commitDate: String?
    var completedAt: Int64?
    var onSubmit: () -> Void = {}
    @ViewState private var isEditing = false
    @AppStorage(SettingKey.showCommitDate) private var showDate = true

    private var text: Binding<String> {
        Binding(get: { commitID ?? "" }, set: {
            let value = $0.trimmingCharacters(in: .whitespacesAndNewlines)
            commitID = value.isEmpty ? nil : value
            commitDate = nil
        })
    }

    private func resolve() {
        guard let id = commitID else { commitDate = nil; onSubmit(); return }
        if commitDate != nil { onSubmit(); return }
        if let commit = model.attempt({ try model.store.resolveCommit(projectId: projectID, id: id) }) {
            commitID = commit.id
            commitDate = commit.timestamp
            onSubmit()
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            if let completedAt {
                PropertyRow(String(localized: "Completed"), symbol: "checkmark.circle") {
                    Text(CommitIDPresentation.date(Date(timeIntervalSince1970: Double(completedAt) / 1000)))
                        .monospacedDigit()
                }
            }
            if showDate {
                Button {
                    if let commitID { model.openCommit(projectID: projectID, id: commitID) }
                } label: {
                    PropertyRow(String(localized: "Committed"), symbol: "", icon: AnyView(
                        Image(systemName: "point.topright.arrow.triangle.backward.to.point.bottomleft.scurvepath.fill")
                            .rotationEffect(.degrees(90))
                            .scaleEffect(x: -1, y: 1)
                    )) {
                        Text(CommitIDPresentation.timestamp(commitDate)).monospacedDigit()
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(commitDate == nil)
                .help(commitDate.map { "Open commit — \($0)" } ?? "No commit linked")
            }
            PropertyRow(String(localized: "Commit ID"), symbol: "", icon: AnyView(CommitGlyph()), isLast: true) {
                HStack(spacing: 8) {
                    PlainTextField(
                        placeholder: String(localized: "Add commit…"), text: text,
                        font: .systemFont(ofSize: NSFont.systemFontSize),
                        displayText: CommitIDPresentation.short(commitID ?? ""),
                        isEditable: isEditing, alignment: NSUserInterfaceLayoutDirection.forward > 0 ? .right : .left,
                        onActivate: {
                            if let commitID, commitDate != nil { CommitIDPresentation.copy(commitID) }
                            else { isEditing = true }
                        },
                        onSubmit: { resolve(); isEditing = false },
                        onEndEditing: { resolve(); isEditing = false }
                    )
                    .frame(width: isEditing ? 130 : 88)
                    .accessibilityLabel("Commit ID; click to copy full hash")
                    .help("Click to copy the full hash. Right-click to change the commit.")

                }
                .contextMenu {
                    Button("Change Commit…") { isEditing = true }
                    Button("Unlink Commit") { commitID = nil; commitDate = nil; onSubmit() }
                        .disabled(commitID == nil)
                    Toggle("Show Commit Date", isOn: $showDate)
                }
            }
        }
    }
}

/// Git's commit mark, drawn at the same optical size and stroke weight as adjacent symbols.
private struct CommitGlyph: View {
    var body: some View {
        ZStack {
            Path { path in
                path.move(to: CGPoint(x: 1, y: 9)); path.addLine(to: CGPoint(x: 17, y: 9))
            }.stroke(style: StrokeStyle(lineWidth: 1.3, lineCap: .round))
            Circle().frame(width: 6, height: 6)
        }.frame(width: 18, height: 18)
    }

}

/// Abbreviate only at presentation boundaries; storage and the clipboard keep the supplied ID.
enum CommitIDPresentation {
    static func date(_ value: Date) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_GB")
        formatter.dateFormat = "dd MMM yyyy HH:mm"
        return formatter.string(from: value)
    }

    static func timestamp(_ value: String?) -> String {
        guard let value, let parsed = ISO8601DateFormatter().date(from: value) else { return "—" }
        return date(parsed)
    }

    static func short(_ value: String) -> String { String(value.prefix(7)) }

    static func copy(_ value: String, to pasteboard: NSPasteboard = .general) {
        pasteboard.clearContents()
        pasteboard.setString(value, forType: .string)
    }
}
