import OpenBoardCore
import SwiftUI

/// Every project in one list, from the list button in the bottom bar or View › All Projects (⌘P), so
/// dozens of projects don't mean swiping through each one. Type to filter, Up and Down to move,
/// Return or a click to slide to the project, Escape to close.
struct ProjectList: View {
    let model: AppModel
    @ViewState private var filter = ""
    @ViewState private var highlighted: String?
    /// Open work items per project, read once when the list opens.
    @ViewState private var openCounts: [String: Int] = [:]

    static let width: CGFloat = 300

    private var shown: [Project] {
        let words = filter.lowercased().split(separator: " ")
        guard !words.isEmpty else { return model.projects }
        return model.projects.filter { project in
            let text = "\(project.name) \(project.key)".lowercased()
            return words.allSatisfy { text.contains($0) }
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                PlainTextField(
                    placeholder: String(localized: "Find a project"), text: $filter, focusesOnAppear: true,
                    onSubmit: openHighlighted, onMove: move, onCancel: close
                )
            }
            .padding(10)
            Divider()
            if shown.isEmpty {
                Text("No projects match “\(filter)”.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 60)
            } else {
                list
            }
            Divider()
            HStack {
                Button("Manage Projects…") { model.isManagingProjects = true }
                Spacer()
                Button("New Project") {
                    close()
                    model.beginNewProject()
                }
            }
            .glassButton()
            .controlSize(.small)
            .padding(10)
        }
        .frame(width: Self.width)
        .onAppear {
            highlighted = model.spaceID ?? model.projects.first?.id
            openCounts = Dictionary(uniqueKeysWithValues: model.projects.map { project in
                (project.id, model.tasks(forProject: project.id).filter { $0.status != .done }.count)
            })
        }
        .onChange(of: filter) {
            if !shown.contains(where: { $0.id == highlighted }) { highlighted = shown.first?.id }
        }
    }

    private var list: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 1) {
                    ForEach(shown, id: \.id) { project in
                        row(project)
                            .id(project.id)
                    }
                }
                .padding(6)
            }
            .frame(maxHeight: 420)
            .fixedSize(horizontal: false, vertical: true)
            .onAppear { if let highlighted { proxy.scrollTo(highlighted, anchor: .center) } }
            .onChange(of: highlighted) { if let highlighted { proxy.scrollTo(highlighted) } }
        }
    }

    private func row(_ project: Project) -> some View {
        let isCurrent = project.id == model.spaceID && model.projectDraft == nil
        return HStack(spacing: 8) {
            ProjectTile(icon: project.icon, size: 18)
            Text(project.name)
                .fontWeight(isCurrent ? .semibold : .regular)
                .lineLimit(1)
            Spacer(minLength: 6)
            if let count = openCounts[project.id], count > 0 {
                Text("\(count)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                    .help("\(count) open work items")
            }
            Text(project.key)
                .font(.caption.weight(.medium))
                .foregroundStyle(.tertiary)
        }
        .padding(.horizontal, 8)
        .frame(height: 30)
        .background {
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(highlighted == project.id ? Color.accentColor.opacity(0.18) : .clear)
        }
        .contentShape(Rectangle())
        .onTapGesture { open(project.id) }
        .onHover { if $0 { highlighted = project.id } }
        .contextMenu { ProjectMenu(model: model, project: project) }
    }

    private func move(_ step: Int) {
        let ids = shown.map(\.id)
        guard !ids.isEmpty else { return }
        let index = highlighted.flatMap { ids.firstIndex(of: $0) } ?? -1
        highlighted = ids[min(max(index + step, 0), ids.count - 1)]
    }

    private func openHighlighted() {
        if let highlighted, shown.contains(where: { $0.id == highlighted }) { open(highlighted) }
    }

    private func open(_ id: String) {
        close()
        model.pager.show(id, model: model)
    }

    private func close() {
        model.isShowingProjectList = false
    }
}

extension AppModel {
    /// Opens the list of all projects beside the bottom bar, showing the sidebar first if it is hidden.
    /// The list opens above the sidebar's bar. A peeking sidebar stays as it is: shown beside the page instead,
    /// it would swap for the other copy and take the list's anchor with it.
    func showProjectList() {
        if !isSidebarPeeking { isSidebarVisible = true }
        isShowingProjectList = true
    }
}
