import AppKit
import OpenBoardCore
import SwiftUI

/// Project name, key, look, and labels, as a sheet over the main window.
struct ProjectSettingsView: View {
    let model: AppModel
    @ViewState private var draft: Project
    @ViewState private var repositoryPath = ""
    @ViewState private var newLabelName = ""
    @ViewState private var newLabelColor = "blue"
    /// Label names as typed, by label id. Save writes the ones that changed.
    @ViewState private var labelNames: [String: String] = [:]
    @Environment(\.dismiss) private var dismiss

    init(model: AppModel, project: Project) {
        self.model = model
        _draft = State(initialValue: project)
        _repositoryPath = State(initialValue: (try? model.store.projectRepository(projectId: project.id)) ?? "")
    }

    private var labels: [TaskLabel] {
        model.labels(forProject: draft.id)
    }

    var body: some View {
        VStack(spacing: 0) {
            Form {
                Section {
                    HStack(spacing: 12) {
                        ProjectTile(icon: draft.icon, size: 40)
                        VStack(alignment: .leading, spacing: 2) {
                            TextField("Name", text: $draft.name)
                                .labelsHidden()
                                .textFieldStyle(.plain)
                                .font(.title3.weight(.semibold))
                            Text("Tasks show as \(draft.key.uppercased())-12")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    TextField("Key", text: $draft.key)
                        .help("1 to 5 letters or digits, starting with a letter")
                    TextField("Description", text: $draft.notes, prompt: Text("What this project is for"), axis: .vertical)
                        .lineLimit(2...4)
                }

                Section("Git repository") {
                    TextField("Local path", text: $repositoryPath, prompt: Text("/path/to/repository"))
                    HStack {
                        Button("Choose Folder…", action: chooseRepository)
                        Spacer()
                        Button("Unlink") { repositoryPath = "" }.disabled(repositoryPath.isEmpty)
                    }
                    Text("Commit IDs resolve against this working tree. Git supplies the full hash and read-only committer timestamp.")
                        .font(.caption).foregroundStyle(.secondary)
                }

                Section("Icon") {
                    IconPicker(icon: $draft.icon)
                        .padding(-12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }

                Section {
                    LabeledContent("Theme") {
                        Button("Edit Theme…") {
                            if commit() {
                                dismiss()
                                model.editTheme(of: draft)
                            }
                        }
                    }
                } footer: {
                    Text("Opens beside the sidebar: colors, light or dark, intensity, and grain, shown live.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }

                Section("Labels") {
                    ForEach(labels, id: \.id) { label in
                        LabelRow(model: model, label: label, name: Binding(
                            get: { labelNames[label.id] ?? label.name },
                            set: { labelNames[label.id] = $0 }
                        ))
                    }
                    HStack(spacing: 8) {
                        ColorDotMenu(selection: $newLabelColor)
                        TextField("New label", text: $newLabelName, prompt: Text("New label"))
                            .labelsHidden()
                            .textFieldStyle(.plain)
                            .onSubmit(addLabel)
                        Button("Add", action: addLabel)
                            .disabled(newLabelName.trimmingCharacters(in: .whitespaces).isEmpty)
                    }
                }
            }
            .formStyle(.grouped)

            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Save", action: save)
                .keyboardShortcut(.defaultAction)
            }
            .padding(16)
        }
        .frame(width: 520, height: 660)
        .alert("Something Went Wrong", isPresented: isPresent(model, \.errorMessage), presenting: model.errorMessage) { _ in
            Button("OK") {}
        } message: { message in
            Text(message)
        }
    }

    private func save() {
        if commit() { dismiss() }
    }

    /// Writes everything in the sheet at once: the project, renamed labels, a label typed but not
    /// yet added, and the linked repository. If the store refuses any of it, nothing is written and the typed text stays.
    private func commit() -> Bool {
        let renamed = labels.compactMap { label -> TaskLabel? in
            guard let name = labelNames[label.id], name != label.name else { return nil }
            var edited = label
            edited.name = name
            return edited
        }
        guard model.saveProjectSettings(
            draft, labels: renamed, newLabelName: newLabelName, newLabelColor: newLabelColor,
            repository: repositoryPath.isEmpty ? nil : repositoryPath)
        else { return false }
        labelNames = [:]
        newLabelName = ""
        return true
    }

    private func chooseRepository() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        if panel.runModal() == .OK, let url = panel.url { repositoryPath = url.path }
    }

    private func addLabel() {
        guard !newLabelName.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        model.createLabel(named: newLabelName, color: newLabelColor, in: draft)
        newLabelName = ""
    }
}

private struct LabelRow: View {
    let model: AppModel
    let label: TaskLabel
    @Binding var name: String
    @ViewState private var color: String

    init(model: AppModel, label: TaskLabel, name: Binding<String>) {
        self.model = model
        self.label = label
        _name = name
        _color = State(initialValue: label.color)
    }

    var body: some View {
        HStack(spacing: 8) {
            ColorDotMenu(selection: $color)
            TextField("Label", text: $name)
                .labelsHidden()
                .textFieldStyle(.plain)
            Button(role: .destructive) {
                model.deleteLabel(label)
            } label: {
                Image(systemName: "trash")
            }
            .glassButton(circle: true)
            .controlSize(.small)
            .help("Delete label")
        }
        .onChange(of: color) {
            // The color saves at once; the name waits for Save.
            var edited = label
            edited.color = color
            model.updateLabel(edited)
        }
    }
}

struct ColorSwatches: View {
    @Binding var selection: String
    var body: some View {
        HStack(spacing: 8) {
            ForEach(Palette.tokens, id: \.self) { token in
                Button {
                    selection = token
                } label: {
                    Circle()
                        .fill(Palette.color(token).gradient)
                        .frame(width: 20, height: 20)
                        .overlay {
                            if selection == token {
                                Circle().strokeBorder(.primary.opacity(0.8), lineWidth: 2).padding(-3)
                            }
                        }
                }
                .buttonStyle(.plain)
                .help(token.capitalized)
            }
        }
        .padding(.vertical, 4)
    }
}

/// A color dot that opens the swatches in a popover. Menus on macOS drop custom shapes from their labels.
private struct ColorDotMenu: View {
    @Binding var selection: String
    @ViewState private var isPicking = false

    var body: some View {
        Button {
            isPicking = true
        } label: {
            Circle()
                .fill(Palette.color(selection).gradient)
                .frame(width: 14, height: 14)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .help("Label color")
        .appKitPopover(isPresented: $isPicking, arrowEdge: .bottom) {
            ColorSwatches(selection: Binding(
                get: { selection },
                set: {
                    selection = $0
                    isPicking = false
                }
            ))
            .padding(12)
        }
    }
}
