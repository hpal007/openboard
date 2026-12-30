import OpenBoardCore
import SwiftUI

/// A pin with the item it points at, for the sidebar's Pinned section.
enum PinnedItem: Identifiable {
    case task(Pin, TaskItem)
    case module(Pin, Module)

    var pin: Pin {
        switch self {
        case .task(let pin, _), .module(let pin, _): pin
        }
    }

    var id: String { pin.id }
}

extension AppModel {
    /// The project's visible pins with their items, in sidebar order.
    func pinnedItems(forProject projectID: String) -> [PinnedItem] {
        let pins = pins(forProject: projectID)
        guard !pins.isEmpty else { return [] }
        let tasks = pins.contains { $0.kind == .task } ? tasks(forProject: projectID) : []
        let modules = modules(forProject: projectID)
        return pins.compactMap { pin in
            switch pin.kind {
            case .task: tasks.first { $0.id == pin.itemId }.map { .task(pin, $0) }
            case .cycle: nil
            case .module: modules.first { $0.id == pin.itemId && !$0.archived }.map { .module(pin, $0) }
            }
        }
    }

    func isPinned(_ kind: PinKind, _ itemID: String, in projectID: String) -> Bool {
        pins(forProject: projectID).contains { $0.kind == kind && $0.itemId == itemID }
    }
}

/// "Pin to Sidebar" or "Unpin from Sidebar" for a task or module.
struct PinMenuItem: View {
    let model: AppModel
    let kind: PinKind
    let itemID: String
    let projectID: String

    var body: some View {
        if model.isPinned(kind, itemID, in: projectID) {
            Button("Unpin from Sidebar") { model.unpin(kind, itemID) }
        } else {
            Button("Pin to Sidebar") { model.pin(kind, itemID) }
        }
    }
}

/// The pinned tasks and modules at the top of a project's sidebar page. Drag to reorder.
struct PinnedSection: View {
    let model: AppModel
    let project: Project

    var body: some View {
        let items = model.pinnedItems(forProject: project.id)
        if !items.isEmpty {
            SidebarSection(model: model, id: "pinned", title: String(localized: "Pinned")) {
                ForEach(items) { item in
                    PinnedRow(model: model, project: project, item: item)
                }
            }
        }
    }
}

private struct PinnedRow: View {
    let model: AppModel
    let project: Project
    let item: PinnedItem
    @ViewState private var isTargeted = false

    private var isOpen: Bool {
        model.destination == .project(project.id)
    }

    var body: some View {
        row
            .overlay(alignment: .top) {
                if isTargeted {
                    Capsule().fill(.tint).frame(height: 2).offset(y: -1)
                }
            }
            .contextMenu {
                Button("Unpin from Sidebar") { model.unpin(item.pin.kind, item.pin.itemId) }
            }
            .draggable(PinDrag(id: item.pin.id)) {
                Text(title).padding(6)
            }
            .dropDestination(for: PinDrag.self) { dropped, _ in
                guard let moved = dropped.first, moved.id != item.pin.id,
                      let index = model.pins(forProject: project.id).firstIndex(where: { $0.id == item.pin.id })
                else { return false }
                model.movePin(moved.id, to: index)
                return true
            } isTargeted: { isTargeted = $0 }
    }

    private var title: String {
        switch item {
        case .task(_, let task): task.title
        case .module(_, let module): module.name
        }
    }

    @ViewBuilder
    private var row: some View {
        switch item {
        case .task(_, let task):
            SidebarRow(
                title: task.title,
                symbol: task.kind.symbol,
                detail: model.identifier(of: task),
                isSelected: isOpen && model.selectedTaskID == task.id
            ) {
                model.open(task)
            }
        case .module(_, let module):
            SidebarRow(
                title: module.name,
                symbol: "shippingbox",
                isSelected: isOpen && model.projectTab == .workItems && model.moduleFilter == module.id
            ) {
                model.destination = .project(project.id)
                model.showWorkItems(module: module)
            }
        }
    }
}

/// A pin being dragged to a new place in the Pinned section.
nonisolated private struct PinDrag: Codable, Transferable {
    let id: String

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .data)
    }
}

/// A sidebar section whose title folds it open and closed, like Arc's folders. Folded sections are
/// remembered by name for every project.
struct SidebarSection<Content: View>: View {
    let model: AppModel
    let id: String
    let title: String
    @ViewBuilder let content: () -> Content
    @AppStorage(SettingKey.foldedSidebarSections) private var folded = ""

    private var isFolded: Bool {
        folded.split(separator: ",").contains { $0 == id }
    }

    var body: some View {
        Button {
            var names = Set(folded.split(separator: ",").map(String.init))
            if isFolded { names.remove(id) } else { names.insert(id) }
            withAnimation(.snappy(duration: 0.2)) { folded = names.sorted().joined(separator: ",") }
        } label: {
            HStack(spacing: 4) {
                Text(title)
                Image(systemName: "chevron.forward")
                    .font(.system(size: 9, weight: .bold))
                    .rotationEffect(.degrees(isFolded ? 0 : 90))
                Spacer()
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .padding(.top, 14)
            .padding(.bottom, 4)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(isFolded ? "Show \(title)" : "Hide \(title)")
        if !isFolded {
            content()
        }
    }
}
