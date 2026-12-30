import OpenBoardCore
import SwiftUI

/// The selected work item, in a panel on the right that sits on the window's themed background like the
/// sidebar, with its parts on Liquid Glass. Details edits the task; History lists every change.
struct TaskPanel: View {
    let model: AppModel
    let task: TaskItem
    @ViewState private var tab = Tab.details
    @AppStorage(SettingKey.themeTint) private var tint: ThemeTint = .window
    @Environment(\.colorScheme) private var systemScheme

    enum Tab: String, CaseIterable {
        case details = "Details"
        case history = "History"
    }

    static let defaultWidth = 330.0
    static let minWidth = 300.0
    /// The page keeps at least this much beside the panel, so the board never disappears behind it.
    static let minPageWidth = 400.0

    /// How wide the panel can be dragged (by its left edge) when `room` is the window's width less the
    /// sidebar and the page frame.
    static func widths(room: Double) -> ClosedRange<Double> {
        minWidth...max(minWidth, room - minPageWidth)
    }

    var body: some View {
        VStack(spacing: 10) {
            HStack(spacing: 8) {
                GlassTabs(selection: $tab, options: Tab.allCases.map { ($0, $0 == .details ? String(localized: "Details") : String(localized: "History")) })
                Button {
                    model.openInSheet(task)
                } label: {
                    Image(systemName: "arrow.up.left.and.arrow.down.right")
                        .font(.system(size: 11, weight: .semibold))
                        .frame(width: 26, height: 26)
                        .contentShape(Circle())
                        .liquidGlass(in: Circle(), interactive: true)
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .help("Open in a Larger Window (⌘O)")
                Button {
                    model.selectedTaskID = nil
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 11, weight: .semibold))
                        .frame(width: 26, height: 26)
                        .contentShape(Circle())
                        .liquidGlass(in: Circle(), interactive: true)
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .help("Close (Escape)")
            }
            .padding(.horizontal, 12)
            .padding(.top, 12)
            switch tab {
            case .details:
                // Kept across selections, not rebuilt per task: SwiftUI leaves a few observers behind
                // each time a text field or scroll view joins the window.
                TaskDetailView(model: model, task: task)
            case .history:
                TaskHistoryView(model: model, task: task)
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .environment(\.colorScheme, model.spaceScheme(tint: tint) ?? systemScheme)
        .onExitCommand { model.selectedTaskID = nil }
        // Rename from Home or Overview edits the title here.
        .onChange(of: model.panelTitleTaskID, initial: true) { if model.panelTitleTaskID != nil { tab = .details } }
        #if TEST_TOOLS
        .onReceive(NotificationCenter.default.publisher(for: Notification.Name("OpenBoardTestSelectHistoryTab"))) { _ in
            tab = .history
        }
        #endif
    }
}

struct TaskDetailView: View {
    let model: AppModel
    let task: TaskItem
    @ViewState private var draft: TaskItem
    /// The title when typing in it began: what Escape puts back.
    @ViewState private var titleBeforeTyping: String?
    /// Title, notes, and commit ID save when you pause, press Return, click ✓, or leave the field, not per key.
    @ViewState private var pendingTextSave: Task<Void, Never>?
    /// How long typing must pause before text fields save on their own.
    private static let typingPause = Duration.seconds(2)
    /// The panel's visible height and the notes editor's top within it, so the notes reach the bottom.
    @ViewState private var visibleHeight: CGFloat = 0
    @ViewState private var notesTop: CGFloat = 0

    init(model: AppModel, task: TaskItem) {
        self.model = model
        self.task = task
        _draft = State(initialValue: task)
    }

    private var lanes: [Lane] {
        model.lanes(forProject: task.projectId)
    }

    private var labels: [TaskLabel] {
        model.labels(forProject: task.projectId)
    }

    var body: some View {
        ScrollViewReader { proxy in
            details
                .onChange(of: task.id) { proxy.scrollTo(Self.top, anchor: .top) }
                // Rename selects the title: it shows, even with the panel scrolled down to the notes.
                .onChange(of: model.panelTitleTaskID) { if model.panelTitleTaskID != nil { proxy.scrollTo(Self.top, anchor: .top) } }
        }
    }

    private static let top = "top"
    nonisolated private static let content = "TaskDetailContent"
    /// The room under the notes editor's top, less its group's and the page's bottom padding.
    private var notesRoom: CGFloat { floor(visibleHeight - notesTop - 24) }
    private static let titleFont = NSFont.systemFont(
        ofSize: NSFont.preferredFont(forTextStyle: .title3).pointSize, weight: .semibold
    )

    private var details: some View {
        ScrollView {
            VStack(spacing: 10) {
                GlassGroup {
                    VStack(alignment: .leading, spacing: 8) {
                        breadcrumb
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            PlainTextField(
                                placeholder: String(localized: "Title"), text: $draft.title, font: Self.titleFont, wraps: true,
                                selectsAll: model.panelTitleTaskID == task.id,
                                onSubmit: saveTitle,
                                // Like Escape in a rename on the board, Escape puts back the title from before the
                                // typing, even saved after a pause. With nothing to put back it closes the panel.
                                onCancel: isTitleUnchanged ? nil : {
                                    draft.title = titleBeforeTyping ?? task.title
                                    saveText()
                                },
                                onBeginEditing: { titleBeforeTyping = task.title },
                                onEndEditing: {
                                    titleBeforeTyping = nil
                                    saveText()
                                },
                                onSelectAll: { model.panelTitleTaskID = nil }
                            )
                            if isTitleUnsaved { SaveTextButton(action: saveTitle) }
                        }
                    }
                    .padding(12)
                }

                GlassGroup {
                    VStack(spacing: 0) {
                        PropertyRow(String(localized: "Status"), symbol: "circle.dashed") {
                            GlassPicker(String(localized: "Status"), selection: laneSelection) {
                                ForEach(lanes, id: \.id) { lane in
                                    Label(lane.name, systemImage: lane.status.symbol).tag(lane.id)
                                }
                            } current: {
                                if let lane = lanes.first(where: { $0.id == task.laneId }) {
                                    Label(lane.name, systemImage: lane.status.symbol)
                                }
                            }
                        }
                        PropertyRow(String(localized: "Type"), symbol: "square.grid.2x2") {
                            GlassPicker(String(localized: "Type"), selection: $draft.kind) {
                                ForEach(TaskKind.all, id: \.self) { kind in
                                    Label(kind.title, systemImage: kind.symbol).tag(kind)
                                }
                            } current: {
                                Label(draft.kind.title, systemImage: draft.kind.symbol)
                            }
                        }
                        PropertyRow(String(localized: "Priority"), symbol: "cellularbars") {
                            GlassPicker(String(localized: "Priority"), selection: $draft.priority) {
                                ForEach(Priority.all, id: \.self) { Text($0.title).tag($0) }
                            } current: {
                                Text(draft.priority.title)
                            }
                        }
                        PropertyRow(String(localized: "Labels"), symbol: "tag", wraps: true) { labelEditor }
                        PropertyRow(String(localized: "Due date"), symbol: "calendar") {
                            GlassDatePicker(day: $draft.dueDate)
                        }
                        PropertyRow(String(localized: "Module"), symbol: "shippingbox", isLast: task.agent.isEmpty) {
                            let modules = model.modules(forProject: task.projectId)
                            GlassPicker(String(localized: "Module"), selection: $draft.moduleId) {
                                Text("None").tag(String?.none)
                                ForEach(modules, id: \.id) { Text($0.name).tag(Optional($0.id)) }
                            } current: {
                                Text(modules.first { $0.id == draft.moduleId }?.name ?? String(localized: "None"))
                            }
                        }
                        if !task.agent.isEmpty {
                            PropertyRow(String(localized: "Agent"), symbol: task.agentSession.symbol, isLast: true) { agentControl }
                        }
                    }
                }

                GlassGroup {
                    TaskCommitFields(model: model, projectID: task.projectId,
                                     commitID: $draft.commitId, commitDate: $draft.commitDate,
                                     completedAt: task.completedAt, onSubmit: saveText)
                }

                let outsideLinks = model.outsideLinks(of: task)
                if !outsideLinks.isEmpty {
                    GlassGroup { OutsideLinkChips(links: outsideLinks).padding(12) }
                }

                let itemLinks = model.links(for: task.id)
                if !itemLinks.isEmpty {
                    GlassGroup {
                        TaskLinksSection(model: model, task: task, items: itemLinks)
                            .padding(12)
                    }
                }

                TaskAttachmentsSection(model: model, task: task)

                GlassGroup {
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Text("Notes")
                                .font(.subheadline.weight(.semibold))
                            Spacer()
                            if draft.notes != task.notes { SaveTextButton(action: saveText) }
                        }
                        .frame(minHeight: 24)
                        // Live Preview: the line being edited shows its Markdown, the rest shows formatted.
                        // They grow with their text down to the panel's bottom, then scroll inside; with less
                        // room than 150 pt they keep 150 pt and the panel scrolls instead.
                        MarkdownEditor(
                            text: $draft.notes,
                            placeholder: String(localized: "Add notes…"),
                            minHeight: 150,
                            maxHeight: max(150, notesRoom),
                            onFocusChange: { isFocused in if !isFocused { saveText() } },
                            onPasteImage: { tempURL, filename in
                                model.attachFile(at: tempURL, to: task.id, filename: filename)?.storageKey
                            }
                        )
                        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .named(Self.content)).minY } action: { notesTop = $0 }
                    }
                    .padding(12)
                }
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 12)
            .id(Self.top)
            .coordinateSpace(.named(Self.content))
        }
        .scrollIndicators(.never)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { visibleHeight = $0 }
        // Menus, switches, and dates save at once (with any typing so far); typing saves after a pause.
        .onChange(of: draft) {
            var others = draft
            others.title = task.title
            others.notes = task.notes
            others.commitId = task.commitId
            others.commitDate = task.commitDate
            if others != task { saveText() } else { saveTextAfterPause() }
        }
        .onDisappear(perform: saveText)
        // Edits from elsewhere (the board, an agent) show here. Words typed but not saved yet stay.
        .onChange(of: task) { old, new in
            // Another work item selected: save this one's typing, then show the new one.
            if old.id != new.id {
                saveText(from: old)
                // What Escape puts back belongs to the item it was typed in.
                titleBeforeTyping = nil
                // Stop editing the title, so typing doesn't carry on into the next item's.
                if let window = NSApp.keyWindow, (window.firstResponder as? NSTextView)?.isFieldEditor == true {
                    window.makeFirstResponder(nil)
                }
                draft = new
                return
            }
            var next = new
            if draft.title != old.title { next.title = draft.title }
            if draft.notes != old.notes { next.notes = draft.notes }
            if draft.commitId != old.commitId,
               !(new.commitId?.hasPrefix(draft.commitId ?? "") ?? false) { next.commitId = draft.commitId }
            if next != draft { draft = next }
        }
    }

    /// Who holds the task. Agents claim; here a person can only hand a held task back.
    @ViewBuilder private var agentControl: some View {
        if task.agentSession.holds {
            Menu {
                Button("Release from \(task.agent)") { model.releaseTask(task) }
            } label: {
                Text("\(task.agent) · \(task.agentSession.title)")
            }
            .glassMenu()
            .help("Held by \(task.agent). Release it so another agent can claim it.")
        } else {
            Text(task.agentSession == .idle ? String(localized: "\(task.agent) · Idle") : task.agent)
                .foregroundStyle(.secondary)
                .help("Last held by \(task.agent)")
        }
    }

    /// Nothing for Escape to put back in the title; spaces at the ends don't count, as the store trims them.
    private var isTitleUnchanged: Bool {
        draft.title.trimmingCharacters(in: .whitespacesAndNewlines)
            == (titleBeforeTyping ?? task.title).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// The store trims titles, so a trailing space being typed isn't an unsaved change.
    private var isTitleUnsaved: Bool {
        draft.title.trimmingCharacters(in: .whitespacesAndNewlines) != task.title
    }

    private func saveTextAfterPause() {
        pendingTextSave?.cancel()
        pendingTextSave = Task {
            try? await Task.sleep(for: Self.typingPause)
            guard !Task.isCancelled else { return }
            saveText()
        }
    }

    private func saveText() {
        saveText(from: task)
    }

    /// Return or ✓ in the title: saved, so Escape no longer puts back the title from before.
    private func saveTitle() {
        saveText()
        if titleBeforeTyping != nil { titleBeforeTyping = draft.title }
    }

    /// `base` is the task the draft was made from: `task`, except just after another one was selected.
    private func saveText(from base: TaskItem) {
        pendingTextSave?.cancel()
        pendingTextSave = nil
        if let id = draft.commitId, draft.commitDate == nil {
            guard let resolved = model.attempt({ try model.store.resolveCommit(projectId: draft.projectId, id: id) }) else { return }
            draft.commitId = resolved.id
            draft.commitDate = resolved.timestamp
        }
        model.save(draft, from: base)
    }

    private var breadcrumb: some View {
        HStack(spacing: 6) {
            if let project = model.project(of: task) {
                ProjectTile(icon: project.icon, size: 16)
                Text(project.name)
                Image(systemName: "chevron.forward")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(.tertiary)
            }
            Text(model.identifier(of: task))
                .monospacedDigit()
            Spacer()
            Button {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(model.identifier(of: task), forType: .string)
            } label: {
                Image(systemName: "doc.on.doc")
            }
            .glassButton(circle: true)
            .controlSize(.mini)
            .help("Copy ID")
        }
        .font(.caption.weight(.medium))
        .foregroundStyle(.secondary)
    }

    private var labelEditor: some View {
        HStack(spacing: 6) {
            let selected = model.labels(of: task)
            if selected.isEmpty {
                Text("None").foregroundStyle(.secondary)
            } else {
                FlowLayout(spacing: 4) {
                    ForEach(selected, id: \.id) { LabelChip(label: $0) }
                }
            }
            Menu {
                ForEach(labels, id: \.id) { label in
                    Toggle(label.name, isOn: Binding(
                        get: { task.labelIds.contains(label.id) },
                        set: { _ in model.toggle(label, on: task) }
                    ))
                }
                if !labels.isEmpty { Divider() }
                Button("Manage Labels…") { model.projectBeingEdited = model.project(of: task) }
            } label: {
                Image(systemName: "plus").font(.system(size: 10, weight: .semibold))
            }
            .glassMenu(circle: true)
            .controlSize(.small)
            .fixedSize()
            .help("Add or remove labels")
        }
        .padding(.vertical, 6)
    }

    private var laneSelection: Binding<String> {
        Binding(
            get: { task.laneId },
            set: { laneID in
                if let lane = lanes.first(where: { $0.id == laneID }) { model.moveTask(task.id, to: lane, at: 0) }
            }
        )
    }



    static func timestamp(_ millis: Int64) -> String {
        Date(timeIntervalSince1970: Double(millis) / 1000).formatted(date: .abbreviated, time: .shortened)
    }
}

/// Every change to the task, newest first: what changed, from what, to what, and when.
struct TaskHistoryView: View {
    let model: AppModel
    let task: TaskItem

    var body: some View {
        let changes = model.history(of: task)
        ScrollView {
            if changes.isEmpty {
                ContentUnavailableView("No Changes Yet", systemImage: "clock.arrow.circlepath",
                                       description: Text("Edits to this work item show here."))
                    .padding(.top, 40)
            } else {
                LazyVStack(spacing: 8) {
                    ForEach(Array(changes.enumerated()), id: \.offset) { _, change in
                        GlassGroup { ChangeRow(model: model, change: change) }
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 12)
            }
        }
        .scrollIndicators(.never)
    }
}

private struct ChangeRow: View {
    let model: AppModel
    let change: TaskChange
    @ViewState private var isHovered = false

    private var symbol: String {
        switch change.field {
        case "created": "plus.circle"
        case "title": "textformat"
        case "notes": "text.alignleft"
        case "status": "circle.dashed"
        case "type": "square.grid.2x2"
        case "priority": "cellularbars"
        case "due date", "commit date": "calendar"
        case "commit ID": "number"
        case "module": "shippingbox"
        case "labels": "tag"
        case "archived": "archivebox"
        case "restored": "arrow.uturn.backward"
        case "agent": "sparkles"
        case "deleted": "trash"
        case "links": "link"
        case "attachments": "paperclip"
        default: "pencil"
        }
    }

    private var title: String {
        switch change.field {
        case "created": String(localized: "Created")
        case "title": String(localized: "Title")
        case "notes": String(localized: "Notes")
        case "status": String(localized: "Status")
        case "type": String(localized: "Type")
        case "priority": String(localized: "Priority")
        case "due date": String(localized: "Due date")
        case "commit date": String(localized: "Commit date")
        case "commit ID": String(localized: "Commit ID")
        case "module": String(localized: "Module")
        case "labels": String(localized: "Labels")
        case "archived": String(localized: "Archived")
        case "restored": String(localized: "Restored")
        case "agent": String(localized: "Agent")
        case "deleted": String(localized: "Deleted")
        case "links": String(localized: "Links")
        case "attachments": String(localized: "Attachments")
        default: change.field.prefix(1).uppercased() + change.field.dropFirst()
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: symbol)
                    .foregroundStyle(.secondary)
                    .frame(width: 16)
                Text(title)
                    .font(.subheadline.weight(.semibold))
                Spacer()
                if change.seq > 0 && change.field != "created" && (isHovered || change.field == "deleted") {
                    Button {
                        model.restore(change)
                    } label: {
                        Image(systemName: "arrow.uturn.backward")
                    }
                    .glassButton(circle: true)
                    .controlSize(.mini)
                    .help(change.field == "deleted" ? "Bring this work item back" : "Revert the change")
                    // No height in the row: the button is taller than the line, and in the row it
                    // made the card grow and shift on hover. It still draws, centered on the line.
                    .frame(height: 0)
                }
                Text(TaskDetailView.timestamp(change.at))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if change.field == "created" {
                Text("In \(change.newValue)")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else if change.field == "archived" || change.field == "restored" {
                EmptyView()
            } else {
                VStack(alignment: .leading, spacing: 3) {
                    value(change.oldValue, isOld: true)
                    HStack(alignment: .firstTextBaseline, spacing: 4) {
                        Image(systemName: "arrow.turn.down.right")
                            .flipsForRightToLeftLayoutDirection(true)
                            .font(.caption)
                            .foregroundStyle(.tertiary)
                        value(change.newValue, isOld: false)
                    }
                }
                .font(.callout)
            }
            if let source {
                Text(source)
                    .font(.caption)
                    .foregroundStyle(change.outcome == "refused" ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .onHover { isHovered = $0 }
    }

    /// Who made the change, and what became of one that came from elsewhere.
    private var source: String? {
        let who = change.actor.isEmpty ? nil : change.actor
        let outcome: String? = switch change.outcome {
        case "applied": String(localized: "synced")
        case "older": String(localized: "not applied: a newer edit won")
        case "refused": String(localized: "refused")
        case "renumbered": String(localized: "renumbered")
        default: nil
        }
        let parts = [who, outcome].compactMap(\.self)
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private func value(_ text: String, isOld: Bool) -> some View {
        Text(text.isEmpty ? String(localized: "None") : (change.field == "commit ID" ? CommitIDPresentation.short(text) : text))
            .contextMenu {
                if change.field == "commit ID", !text.isEmpty {
                    Button("Copy Full Commit ID") { CommitIDPresentation.copy(text) }
                }
            }
            .lineLimit(change.field == "notes" ? 4 : 2)
            .foregroundStyle(isOld ? .secondary : .primary)
            .strikethrough(isOld && !text.isEmpty, color: .secondary)
            .italic(text.isEmpty)
    }
}

/// Outgoing and incoming item links (`blocks`, `blocked by`, `relates to`, `evidence`).
private struct TaskLinksSection: View {
    let model: AppModel
    let task: TaskItem
    let items: [ItemLink]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Links")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                Button {
                    model.taskAddingLink = task
                } label: {
                    Image(systemName: "plus")
                }
                .glassButton(circle: true)
                .controlSize(.mini)
                .help("Add Link… (⌘L)")
                .accessibilityLabel("Add Link")
            }
            VStack(alignment: .leading, spacing: 6) {
                ForEach(items, id: \.id) { link in
                    let outgoing = link.sourceItem == task.id
                    let targetID = link.kind == .evidence ? nil : (outgoing ? link.targetItem : link.sourceItem)
                    let targetTask = targetID.flatMap { model.findTask(byID: $0) }
                    LinkRow(model: model, task: task, link: link, targetTask: targetTask)
                }
            }
        }
    }
}

private struct LinkRow: View {
    let model: AppModel
    let task: TaskItem
    let link: ItemLink
    let targetTask: TaskItem?

    private var outgoing: Bool {
        link.sourceItem == task.id
    }

    private var badge: String {
        switch (link.kind, outgoing) {
        case (.blocks, true): String(localized: "Blocks")
        case (.blocks, false): String(localized: "Blocked by")
        case (.relates, _): String(localized: "Relates to")
        case (.evidence, _): String(localized: "Evidence")
        }
    }

    private var labelText: String {
        if link.kind == .evidence {
            return link.targetRef ?? ""
        }
        if let other = targetTask {
            return "\(model.identifier(of: other)) · \(other.title)"
        }
        return (outgoing ? link.targetItem : link.sourceItem) ?? ""
    }

    private var isCritical: Bool {
        link.kind == .blocks && !outgoing
    }

    private var webURL: URL? {
        link.kind == .evidence ? link.targetRef.flatMap(WebLink.url) : nil
    }

    var body: some View {
        HStack(spacing: 8) {
            Button {
                if let targetTask {
                    model.open(targetTask)
                } else if let webURL {
                    NSWorkspace.shared.open(webURL)
                }
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(badge)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Text(labelText)
                        .font(.callout)
                        .foregroundStyle(isCritical ? .red : .primary)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(targetTask == nil && webURL == nil)

            Button {
                model.deleteItemLink(id: link.id)
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .semibold))
            }
            .glassButton(circle: true)
            .controlSize(.mini)
            .help("Remove link")
            .accessibilityLabel("Remove link")
        }
    }
}

/// A rounded Liquid Glass group, like the sidebar's controls.
struct GlassGroup<Content: View>: View {
    @ViewBuilder let content: () -> Content

    var body: some View {
        content()
            .frame(maxWidth: .infinity, alignment: .leading)
            .liquidGlass(in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}

/// Details and History as a glass track with a sliding selection, like the sidebar's glass controls.
/// A menu picker drawn as a glass capsule showing the current value. The options are a regular picker
/// inside the menu, so they keep their checkmarks and keyboard handling.
private struct GlassPicker<Value: Hashable, Options: View, Current: View>: View {
    let title: String
    @Binding var selection: Value
    @ViewBuilder let options: () -> Options
    @ViewBuilder let current: () -> Current

    init(
        _ title: String, selection: Binding<Value>,
        @ViewBuilder options: @escaping () -> Options, @ViewBuilder current: @escaping () -> Current
    ) {
        self.title = title
        _selection = selection
        self.options = options
        self.current = current
    }

    var body: some View {
        Menu {
            Picker(title, selection: $selection) { options() }
                .pickerStyle(.inline)
                .labelsHidden()
        } label: {
            HStack(spacing: 5) {
                current()
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(.secondary)
            }
        }
        .glassMenu()
        .controlSize(.small)
        .accessibilityLabel(title)
    }
}

/// ✓ beside a title or notes with unsaved typing.
private struct SaveTextButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "checkmark")
                .font(.system(size: 10, weight: .bold))
        }
        .glassButton(prominent: true)
        .controlSize(.small)
        .help("Save")
        .transition(.scale.combined(with: .opacity))
    }
}

/// A property line in the task panel: icon and name on the left, its control on the right.
struct PropertyRow<Control: View>: View {
    let title: String
    let symbol: String
    var icon: AnyView?
    var isLast = false
    var wraps = false
    @ViewBuilder let control: () -> Control

    init(
        _ title: String, symbol: String, icon: AnyView? = nil, isLast: Bool = false, wraps: Bool = false,
        @ViewBuilder control: @escaping () -> Control
    ) {
        self.title = title
        self.symbol = symbol
        self.icon = icon
        self.isLast = isLast
        self.wraps = wraps
        self.control = control
    }

    var body: some View {
        HStack(spacing: 8) {
            Group {
                if let icon { icon } else { Image(systemName: symbol) }
            }
            .foregroundStyle(.secondary)
            .frame(width: 18)
            Text(title)
                .fixedSize(horizontal: wraps, vertical: false)
            Spacer(minLength: 8)
            control()
                .labelsHidden()
                .pickerStyle(.menu)
                .fixedSize(horizontal: !wraps, vertical: true)
        }
        .padding(.horizontal, 12)
        .frame(minHeight: 38)
        .overlay(alignment: .bottom) {
            if !isLast { Divider().padding(.leading, 38) }
        }
    }
}

/// Where a connector tied this work item to an outside one: a chip per link, the same for every
/// connector, opening the outside item when it has a web address.
private struct OutsideLinkChips: View {
    let links: [OutsideLink]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Linked")
                .font(.subheadline.weight(.semibold))
            FlowLayout(spacing: 6) {
                ForEach(links, id: \.id) { link in
                    let webURL = WebLink.url(link.url)
                    Button {
                        if let webURL { NSWorkspace.shared.open(webURL) }
                    } label: {
                        Label {
                            Text(verbatim: "\(link.connector) \(link.outsideId)")
                                .lineLimit(1)
                        } icon: {
                            Image(systemName: webURL == nil ? "link" : "arrow.up.forward.square")
                        }
                    }
                    .glassButton()
                    .controlSize(.small)
                    .disabled(webURL == nil)
                    .help(link.url.isEmpty ? String(localized: "Tied by \(link.connector)") : link.url)
                    .contextMenu {
                        Button("Copy \(link.outsideId)") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(link.outsideId, forType: .string)
                        }
                        if !link.url.isEmpty {
                            Button("Copy Link") {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(link.url, forType: .string)
                            }
                        }
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
