import OpenBoardCore
import SwiftUI

/// The New Project form, as a sidebar page after the last project (like Arc's "Create a Space"). The
/// tile, theme, and task id preview follow every change; nothing is saved until Create.
struct NewProjectPage: View {
    @Bindable var model: AppModel
    @ViewState private var isPickingIcon = false
    @FocusState private var isNameFocused: Bool

    private var draft: Project? {
        model.projectDraft
    }

    var body: some View {
        if let draft {
            ScrollView {
                VStack(spacing: 14) {
                    ProjectTile(icon: draft.icon, size: 44)
                        .padding(.top, 18)
                        .animation(.snappy(duration: 0.2), value: draft.icon)
                    VStack(spacing: 4) {
                        Text("New Project")
                            .font(.title3.weight(.semibold))
                        Text("Each project gets its own page, colors, and task ids.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    }

                    HStack(spacing: 6) {
                        Button {
                            isPickingIcon.toggle()
                        } label: {
                            ProjectGlyph(icon: draft.icon, size: 13)
                                .frame(width: 30, height: 30)
                                .contentShape(Circle())
                                .liquidGlass(in: Circle(), interactive: true)
                        }
                        .buttonStyle(.plain)
                        .help("Icon and color")
                        .appKitPopover(isPresented: $isPickingIcon, arrowEdge: .trailing) {
                            IconPicker(icon: field(\.icon, draft))
                        }
                        TextField("Project name", text: field(\.name, draft))
                            .glassField()
                            .focused($isNameFocused)
                            .onSubmit(create)
                    }

                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Text("Key")
                                .foregroundStyle(.secondary)
                                .fixedSize()
                                .frame(minWidth: 28, alignment: .leading)
                            TextField(model.draftKey.isEmpty ? "KEY" : model.draftKey, text: keyField)
                                .glassField()
                                .onSubmit(create)
                        }
                        Text("Tasks show as \(model.draftKey.isEmpty ? "KEY" : model.draftKey)-1")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .padding(.leading, 40)
                    }

                    Button {
                        model.themeEditorProjectID = SpacePager.draftID
                    } label: {
                        Label("Choose a Theme…", systemImage: "paintpalette")
                            .frame(maxWidth: .infinity)
                    }
                    .glassButton()
                    .controlSize(.large)
                    .appKitPopover(isPresented: isEditingTheme, arrowEdge: .trailing) {
                        ThemeEditor(model: model, project: draft)
                    }

                    VStack(spacing: 6) {
                        Button(action: create) {
                            Text("Create Project")
                                .frame(maxWidth: .infinity)
                        }
                        .glassButton(prominent: true)
                        .controlSize(.large)
                        .disabled(draft.name.trimmingCharacters(in: .whitespaces).isEmpty)
                        Button("Cancel") { model.cancelNewProject() }
                            .glassButton()
                            .help("Cancel (Escape)")
                    }
                    .padding(.top, 4)
                }
                .padding(.horizontal, 18)
                .padding(.bottom, 16)
            }
            .scrollIndicators(.never)
            .onExitCommand { model.cancelNewProject() }
            .task {
                // Focus once the page is in the window; setting it during the first layout can be lost.
                try? await Task.sleep(for: .milliseconds(80))
                isNameFocused = true
            }
        }
    }

    /// A field of the draft. `shown` stands in while the form slides away after the draft is gone.
    private func field<Value>(_ keyPath: WritableKeyPath<Project, Value>, _ shown: Project) -> Binding<Value> {
        Binding(
            get: { (model.projectDraft ?? shown)[keyPath: keyPath] },
            set: { model.projectDraft?[keyPath: keyPath] = $0 }
        )
    }

    /// Empty follows the name; anything typed is kept as the key.
    private var keyField: Binding<String> {
        Binding(
            get: { model.draftKeyEdited ? (model.projectDraft?.key ?? "") : "" },
            set: { value in
                let key = String(value.uppercased().filter { $0.isLetter || $0.isNumber }.prefix(5))
                model.projectDraft?.key = key
                model.draftKeyEdited = !key.isEmpty
            }
        )
    }

    private var isEditingTheme: Binding<Bool> {
        Binding(
            get: { model.themeEditorProjectID == SpacePager.draftID },
            set: { if !$0 && model.themeEditorProjectID == SpacePager.draftID { model.themeEditorProjectID = nil } }
        )
    }

    private func create() {
        guard let draft, !draft.name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        model.createDraftProject()
    }
}

/// The icon grid (SF Symbols or emoji) and color swatches for a project.
/// The page past the last project: a "+" to start a new one. A swipe that lands here opens the form.
struct PlusPage: View {
    let model: AppModel

    var body: some View {
        VStack(spacing: 10) {
            Spacer()
            Button {
                model.beginNewProject()
            } label: {
                Image(systemName: "plus")
                    .font(.system(size: 22, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 52, height: 52)
                    .background(Circle().fill(.tint))
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .help("New Project (⇧⌘N)")
            Text("New Project")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(.secondary)
            Spacer()
            Spacer()
        }
        .frame(maxWidth: .infinity)
    }
}

private extension View {
    /// A plain text field on a glass capsule, like the controls around it.
    func glassField() -> some View {
        textFieldStyle(.plain)
            .padding(.horizontal, 12)
            .frame(height: 30)
            .liquidGlass(in: Capsule())
    }
}
