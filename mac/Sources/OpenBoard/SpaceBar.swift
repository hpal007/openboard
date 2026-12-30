import OpenBoardCore
import SwiftUI

/// The bar along the bottom: all projects on the left, the project icons in the middle, New Project on
/// the right. Click an icon to slide to that project; drag icons to reorder projects. Settings is ⌘,.
struct SpaceBar: View {
    let model: AppModel

    var body: some View {
        HStack(spacing: 6) {
            BarButton(symbol: "list.bullet", help: String(localized: "All Projects (⌘P)")) {
                model.isShowingProjectList.toggle()
            }
            .appKitPopover(isPresented: projectListShown, arrowEdge: .top) {
                ProjectList(model: model)
            }
            SpaceIcons(model: model)
                .frame(maxWidth: .infinity)
            if let first = model.connectorsNeedingAttention.first {
                BarButton(symbol: "puzzlepiece.extension", help: String(localized: "\(first.name): \(first.attention)")) {
                    model.showConnectors()
                }
                .overlay(alignment: .topTrailing) {
                    Circle()
                        .fill(.orange)
                        .frame(width: 7, height: 7)
                        .offset(x: -3, y: 3)
                        .allowsHitTesting(false)
                }
            }
            BarButton(symbol: "plus", help: String(localized: "New Project (⇧⌘N)")) {
                model.beginNewProject()
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
    }

    private var projectListShown: Binding<Bool> {
        Binding(get: { model.isShowingProjectList }, set: { model.isShowingProjectList = $0 })
    }
}

/// A bare icon at either end of the bar, like Arc's: no glass behind it, brighter under the pointer.
private struct BarButton: View {
    let symbol: String
    let help: String
    let action: () -> Void
    @ViewState private var isHovered = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(isHovered ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
                .frame(width: 28, height: 28)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .onHover { isHovered = $0 }
        .help(help)
    }
}

/// The project icons in one glass capsule. Up to four show; with more, they scroll inside it and the
/// current one stays in view.
private struct SpaceIcons: View {
    let model: AppModel

    private static let visibleCount = 4
    static let iconSize = 26.0
    private static let spacing = 2.0

    var body: some View {
        let scrolls = model.projects.count > Self.visibleCount
        Group {
            if scrolls {
                ScrollViewReader { proxy in
                    // Lazy, so dozens of projects build only the icons in view.
                    ScrollView(.horizontal) { LazyHStack(spacing: Self.spacing) { iconList }.scrollTargetLayout() }
                        .scrollIndicators(.never)
                        // Whole icons only, never a half one at either edge.
                        .scrollTargetBehavior(.viewAligned)
                        .frame(width: Self.width(of: Self.visibleCount), height: Self.iconSize)
                        .onAppear { scroll(proxy, animated: false) }
                        .onChange(of: model.spaceID) { scroll(proxy, animated: true) }
                }
            } else {
                HStack(spacing: Self.spacing) { iconList }
            }
        }
        .padding(3)
        .clipShape(Capsule())
        .liquidGlass(in: Capsule())
    }

    private var iconList: some View {
        ForEach(Array(model.projects.enumerated()), id: \.element.id) { index, project in
            SpaceIcon(model: model, project: project, index: index)
                .id(project.id)
        }
    }

    private static func width(of count: Int) -> Double {
        Double(count) * iconSize + Double(max(count - 1, 0)) * spacing
    }

    /// Brings the current project's icon into view, second from the left where it can be, so the icons
    /// on both sides of it show too.
    private func scroll(_ proxy: ScrollViewProxy, animated: Bool) {
        let ids = model.projects.map(\.id)
        guard let current = model.spaceID.flatMap(ids.firstIndex(of:)) else { return }
        let first = min(max(current - 1, 0), max(ids.count - Self.visibleCount, 0))
        withAnimation(animated ? .snappy : nil) { proxy.scrollTo(ids[first], anchor: .leading) }
    }
}

private struct SpaceIcon: View {
    let model: AppModel
    let project: Project
    let index: Int
    @ViewState private var isHovered = false
    @ViewState private var isTargeted = false

    private var isCurrent: Bool {
        model.projectDraft == nil && model.spaceID == project.id
    }

    /// The icon shows for the current project and under the pointer; the rest are dots.
    private var showsIcon: Bool {
        !project.icon.isEmpty && (isCurrent || isHovered || isTargeted)
    }

    var body: some View {
        Button {
            model.pager.show(project.id, model: model)
        } label: {
            // Like Arc: the current project shows its icon (a larger dot without one), the others are
            // small dim dots that turn into their icon under the pointer. Nothing behind them.
            Group {
                if showsIcon {
                    ProjectGlyph(icon: project.icon, size: 13)
                        .foregroundStyle(isCurrent ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
                } else {
                    let size: CGFloat = isCurrent || isHovered ? 8 : 5
                    Circle()
                        .fill(isCurrent ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
                        .frame(width: size, height: size)
                        .opacity(isCurrent || isHovered ? 1 : 0.55)
                }
            }
            .animation(.snappy(duration: 0.15), value: showsIcon)
            .frame(width: SpaceIcons.iconSize, height: SpaceIcons.iconSize)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .help(index < 9 ? "\(project.name) (⌃\(index + 1))" : project.name)
        .accessibilityLabel(project.name)
        .contextMenu { ProjectMenu(model: model, project: project) }
        .draggable(ProjectDrag(id: project.id)) {
            ProjectTile(icon: project.icon, size: 22)
        }
        .dropDestination(for: ProjectDrag.self) { items, _ in
            guard let moved = items.first, moved.id != project.id else { return false }
            model.moveProject(moved.id, to: index)
            return true
        } isTargeted: { isTargeted = $0 }
    }
}

/// A project icon being dragged to a new place in the bar.
nonisolated private struct ProjectDrag: Codable, Transferable {
    let id: String

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .data)
    }
}
