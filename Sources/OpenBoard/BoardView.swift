import OpenBoardCore
import SwiftUI

struct BoardView: View {
    let model: AppModel
    @AppStorage(SettingKey.showBacklogColumn) private var showsBacklog = true
    @ViewState private var scrollPosition = ScrollPosition(edge: .leading)
    @ViewState private var scrollMetrics = BoardScrollMetrics()
    @ViewState private var viewportWidth: CGFloat = 0
    @GestureState private var isDragging = false

    private var drag: BoardDrag {
        model.boardDrag
    }

    private var columns: [Lane] {
        showsBacklog ? model.lanes : model.boardLanes
    }

    /// Lanes shrink a little (to `Board.minLaneWidth`) before the board scrolls sideways.
    private var laneWidth: CGFloat {
        let count = CGFloat(max(1, columns.count))
        let room = viewportWidth - 32 - Board.laneSpacing * count - AddLaneColumn.collapsedWidth
        return (room / count).clamped(to: Board.minLaneWidth...Board.laneWidth)
    }

    var body: some View {
        ScrollView(.horizontal) {
            HStack(alignment: .top, spacing: Board.laneSpacing) {
                ForEach(columns, id: \.id) { lane in
                    LaneColumn(model: model, lane: lane, drag: drag)
                }
                AddLaneColumn(model: model)
            }
            .environment(\.laneWidth, laneWidth)
            .padding(16)
            .frame(maxHeight: .infinity, alignment: .top)
        }
        .scrollPosition($scrollPosition)
        .onScrollGeometryChange(for: ScrollGeometry.self, of: { $0 }) { _, geometry in
            scrollMetrics.geometry = geometry
            drag.scrolled(model: model)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: {
            drag.viewportWidth = $0
            viewportWidth = $0
        }
        .coordinateSpace(.named(Board.space))
        #if TEST_TOOLS
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
            drag.testBoardFrame = $0
        }
        #endif
        .overlay(alignment: .topLeading) { LiftedCard(model: model, pointer: drag.pointer) }
        .onAppear { drag.scrollBy = scrollHorizontally(by:) }
        .onDisappear { drag.detach(model: model) }
        .contentShape(Rectangle())
        .onTapGesture { model.selectedTaskID = nil }
        // Lazy rows may disappear while edge scrolling. The persistent board must own
        // pointer updates and release, including after the original card is recycled.
        .gesture(
            DragGesture(minimumDistance: 4, coordinateSpace: .named(Board.space))
                .updating($isDragging) { _, active, _ in active = true }
                .onChanged { drag.update(location: $0.location, start: $0.startLocation, model: model) }
                .onEnded { _ in
                    if let task = drag.pointer.task { drag.end(task, model: model) }
                }
        )
        .onChange(of: isDragging) {
            guard !isDragging, let task = drag.pointer.task else { return }
            Task { drag.abandon(task, model: model) }
        }
        .focusable()
        .focusEffectDisabled()
        .onDeleteCommand {
            if let task = model.selectedTask { model.requestDelete(task) }
        }
        .onExitCommand { model.selectedTaskID = nil }
    }

    private func scrollHorizontally(by step: CGFloat) -> Bool {
        guard let scrollGeometry = scrollMetrics.geometry else { return false }
        let limit = max(scrollGeometry.contentSize.width - scrollGeometry.containerSize.width, 0)
        let x = min(max(scrollGeometry.contentOffset.x + step, 0), limit)
        guard x != scrollGeometry.contentOffset.x else { return false }
        scrollPosition.scrollTo(x: x)
        return true
    }
}

private struct LaneColumn: View {
    let model: AppModel
    let lane: Lane
    let drag: BoardDrag
    @AppStorage(SettingKey.doneWindow) private var doneWindow: DoneWindow = .month
    @AppStorage(SettingKey.newTaskPosition) private var newTaskPosition: NewTaskPosition = .bottom
    @AppStorage(SettingKey.density) private var density: CardDensity = .comfortable
    @ViewState private var viewportHeight: CGFloat = 0
    @ViewState private var scrollPosition = ScrollPosition(edge: .top)
    @ViewState private var scrollMetrics = BoardScrollMetrics()
    @Namespace private var placeholderSpace
    @Environment(\.laneWidth) private var laneWidth

    /// Where the dragged card would land, counted among the lane's other cards. `nil` when no drag is over this lane.
    private var dropSlot: Int? {
        guard let target = model.dragging?.target, target.laneID == lane.id else { return nil }
        return target.slot
    }

    private var tasks: [TaskItem] {
        model.visibleTasks(in: lane, doneCutoff: doneWindow.cutoffMillis)
    }

    private var isAdding: Bool {
        model.addingTaskInLaneID == lane.id
    }

    var body: some View {
        let tasks = tasks
        let hiddenDoneCount = lane.status == .done
            ? model.tasks(in: lane).filter(model.matchesFilters).count - tasks.count : 0
        VStack(alignment: .leading, spacing: 0) {
            LaneHeader(model: model, lane: lane, count: tasks.count)
                .padding(.horizontal, 12)
                .padding(.top, 12)
                .padding(.bottom, 8)

            ScrollView(.vertical) {
                content(tasks: tasks, hiddenDoneCount: hiddenDoneCount)
                    .padding(.horizontal, 8)
                    .padding(.bottom, 4)
                    .frame(minHeight: viewportHeight, alignment: .top)
            }
            .scrollIndicators(.never)
            .scrollPosition($scrollPosition)
            .onScrollGeometryChange(for: ScrollGeometry.self, of: { $0 }) { _, geometry in
                scrollMetrics.geometry = geometry
                drag.scrolled(model: model)
            }
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Board.space)) } action: {
                viewportHeight = $0.height
                drag.geometry.viewports[lane.id] = $0
            }
            .onAppear { drag.scrollLaneBy[lane.id] = scrollVertically(by:) }
        }
        .frame(width: laneWidth)
        .frame(maxHeight: .infinity, alignment: .top)
        .background(
            RoundedRectangle(cornerRadius: Board.laneCorner, style: .continuous)
                .fill(.quaternary.opacity(dropSlot == nil ? 0.3 : 0.5))
        )
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Board.space)) } action: {
            drag.geometry.lanes[lane.id] = $0
        }
        .onChange(of: tasks, initial: true) { _, tasks in
            drag.geometry.orders[lane.id, default: BoardDropLayout()].update(tasks.map(\.id))
        }
        .onDisappear {
            drag.scrollLaneBy[lane.id] = nil
            drag.geometry.orders[lane.id] = nil
            drag.geometry.viewports[lane.id] = nil
            drag.geometry.placeholders[lane.id] = nil
            drag.geometry.lanes[lane.id] = nil
        }
    }

    /// Each item carries its own gap below it instead of using stack spacing, so a dragged card that
    /// collapses to nothing leaves no gap. Stack spacing would keep one, and the cards under it would
    /// jump by that gap when the card lands.
    private func content(tasks: [TaskItem], hiddenDoneCount: Int) -> some View {
        let draggedIndex = tasks.firstIndex { $0.id == model.dragging?.taskID }
        let otherCount = tasks.count - (draggedIndex == nil ? 0 : 1)
        return LazyVStack(spacing: 0) {
            if isAdding && newTaskPosition == .top {
                spaced(NewTaskField(model: model, lane: lane))
            }
            ForEach(Array(tasks.enumerated()), id: \.element.id) { index, task in
                let slot = index - ((draggedIndex.map { $0 < index } ?? false) ? 1 : 0)
                VStack(spacing: 0) {
                    if let dropSlot, index != draggedIndex, slot == dropSlot {
                        spaced(placeholder(slot: dropSlot))
                    }
                    let isCollapsed = dropSlot != nil && model.dragging?.taskID == task.id
                    BoardCard(model: model, task: task, drag: drag, isCollapsed: isCollapsed)
                        .padding(.bottom, isCollapsed ? 0 : density.spacing)
                }
            }
            if let dropSlot, dropSlot >= otherCount {
                spaced(placeholder(slot: dropSlot))
            }
            if isAdding && newTaskPosition == .bottom {
                spaced(NewTaskField(model: model, lane: lane))
            }
            if tasks.isEmpty && !isAdding && dropSlot == nil {
                spaced(emptyHint)
            }
            if !isAdding {
                spaced(newTaskButton)
            }
            if hiddenDoneCount > 0 {
                Text("\(hiddenDoneCount) older hidden · \(doneWindow.title.lowercased()) shown")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 4)
            }
        }
    }

    private func spaced(_ item: some View) -> some View {
        item.padding(.bottom, density.spacing)
    }

    private var emptyHint: some View {
        Text(model.hasActiveFilters ? "No matching tasks" : "Drop tasks here")
            .font(.callout)
            .foregroundStyle(.tertiary)
            .frame(maxWidth: .infinity, minHeight: 64)
            .background(
                RoundedRectangle(cornerRadius: Board.cardCorner, style: .continuous)
                    .strokeBorder(.quaternary, style: StrokeStyle(lineWidth: 1, dash: [4, 4]))
            )
    }

    private var newTaskButton: some View {
        Button {
            model.addingTaskInLaneID = lane.id
        } label: {
            Label("New task", systemImage: "plus")
                .font(.system(size: 12, weight: .medium))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 4)
                .padding(.vertical, 6)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
    }

    private func scrollVertically(by step: CGFloat) -> Bool {
        guard let geometry = scrollMetrics.geometry else { return false }
        let limit = max(geometry.contentSize.height - geometry.containerSize.height, 0)
        let y = min(max(geometry.contentOffset.y + step, 0), limit)
        guard y != geometry.contentOffset.y else { return false }
        scrollPosition.scrollTo(y: y)
        return true
    }

    private func placeholder(slot: Int) -> some View {
        DropPlaceholder(height: model.dragging?.height)
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Board.space)) } action: {
                drag.measuredPlaceholder($0, laneID: lane.id, slot: slot, model: model)
            }
            .onDisappear {
                if drag.geometry.placeholders[lane.id]?.slot == slot {
                    drag.geometry.placeholders[lane.id] = nil
                }
            }
            .matchedGeometryEffect(id: "placeholder", in: placeholderSpace)
            .id(slot)
    }
}

/// A card that can be dragged. While it is dragged, its spot shows as a dashed outline; while the drag
/// is over its own lane, the spot closes, because the landing placeholder takes over.
private struct BoardCard: View {
    let model: AppModel
    let task: TaskItem
    let drag: BoardDrag
    let isCollapsed: Bool
    @ViewState private var measurementID = UUID()

    private var isDragged: Bool {
        model.dragging?.taskID == task.id
    }

    var body: some View {
        TaskCard(
            task: task,
            identifier: model.identifier(of: task),
            labels: model.labels(of: task),
            module: model.module(of: task),
            isSelected: model.selectedTaskID == task.id,
            isRenaming: model.renamingTaskID == task.id,
            onTitleClick: { model.clickTitle(of: task) },
            onRename: { title in
                if let title { model.renameTask(task, to: title) } else { model.renamingTaskID = nil }
            }
        )
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Board.space)) } action: {
            drag.geometry.measureCard(task.id, owner: measurementID, frame: $0)
            drag.scrolled(model: model)
        }
        .onDisappear { drag.geometry.removeCard(task.id, owner: measurementID) }
        .opacity(isDragged ? 0 : 1)
        .overlay {
            if isDragged && !isCollapsed && model.dragging?.isLanding == false {
                DropPlaceholder(height: nil, isOrigin: true)
            }
        }
        .frame(height: isCollapsed ? 0 : nil, alignment: .top)
        .clipped()
        .onTapGesture { model.selectedTaskID = task.id }
        .contextMenu { TaskMenu(model: model, task: task) }
        .transaction { transaction in
            // The dropped card takes the lifted card's place at once; only the cards around it animate.
            if model.settlingTaskID == task.id { transaction.animation = nil }
        }
        .transition(.identity)
    }
}

/// Dashed outline where a dragged card will land (`isOrigin` false) or where it came from.
struct DropPlaceholder: View {
    let height: CGFloat?
    var isOrigin = false

    var body: some View {
        RoundedRectangle(cornerRadius: Board.cardCorner, style: .continuous)
            .fill(isOrigin ? AnyShapeStyle(.clear) : AnyShapeStyle(.tint.opacity(0.08)))
            .strokeBorder(
                isOrigin ? AnyShapeStyle(.secondary.opacity(0.6)) : AnyShapeStyle(.tint.opacity(0.7)),
                style: StrokeStyle(lineWidth: 1.5, dash: [6, 4])
            )
            .frame(height: isOrigin ? nil : Self.height(for: height))
            .transition(.asymmetric(insertion: .opacity, removal: .identity))
    }

    static func height(for cardHeight: CGFloat?) -> CGFloat {
        max(cardHeight ?? 64, 44)
    }
}

private struct LaneHeader: View {
    let model: AppModel
    let lane: Lane
    let count: Int

    var body: some View {
        HStack(spacing: 8) {
            StatusIcon(status: lane.status)
            Text(lane.name)
                .font(.system(size: 13, weight: .semibold))
                .lineLimit(1)
            Text("\(count)")
                .font(.system(size: 11, weight: .semibold).monospacedDigit())
                .foregroundStyle(.secondary)
                .padding(.horizontal, 6)
                .frame(minWidth: 20, minHeight: 18)
                .background(Capsule().fill(.quaternary.opacity(0.8)))
            Spacer(minLength: 4)
            Group {
                Button {
                    model.addingTaskInLaneID = lane.id
                } label: {
                    Image(systemName: "plus")
                }
                .glassButton(circle: true)
                .help("Add a task to \(lane.name)")
                Menu {
                    LaneMenu(model: model, lane: lane)
                } label: {
                    Image(systemName: "ellipsis")
                }
                .glassMenu(circle: true)
                .help("Lane options")
            }
            .controlSize(.small)
            .foregroundStyle(.secondary)
        }
        .contextMenu { LaneMenu(model: model, lane: lane) }
    }
}

struct LaneMenu: View {
    let model: AppModel
    let lane: Lane

    var body: some View {
        Button("Rename…") { model.laneBeingRenamed = lane }
        if lane.status != .backlog {
            Menu("Counts As") {
                Picker("Counts As", selection: Binding(get: { lane.status }, set: { model.setStatus($0, of: lane) })) {
                    ForEach(TaskStatus.boardKinds, id: \.self) { status in
                        Label(status.title, systemImage: status.symbol).tag(status)
                    }
                }
                .pickerStyle(.inline)
                .labelsHidden()
                Divider()
                Text("Tasks in this lane count as this status in")
                Text("progress, Home, and completion dates.")
            }
            Divider()
            Button("Move Left") { model.move(lane, by: -1) }
                .disabled(!model.canMove(lane, by: -1))
            Button("Move Right") { model.move(lane, by: 1) }
                .disabled(!model.canMove(lane, by: 1))
            Divider()
            Button("Delete Lane…", role: .destructive) { model.lanePendingDeletion = lane }
        }
    }
}

/// A round + after the last lane; it opens into a name field.
private struct AddLaneColumn: View {
    let model: AppModel
    @ViewState private var isEditing = false
    @ViewState private var name = ""
    @FocusState private var isFocused: Bool
    @Environment(\.laneWidth) private var laneWidth

    static let collapsedWidth: CGFloat = 36

    var body: some View {
        if isEditing {
            TextField("Lane name", text: $name)
                .textFieldStyle(.plain)
                .font(.system(size: 13, weight: .semibold))
                .focused($isFocused)
                .onAppear { isFocused = true }
                .onSubmit {
                    model.createLane(named: name)
                    close()
                }
                .onExitCommand { close() }
                .onChange(of: isFocused) { if !isFocused { close() } }
                .padding(.horizontal, 12)
                .frame(width: laneWidth, height: 44, alignment: .leading)
                .liquidGlass(in: RoundedRectangle(cornerRadius: Board.laneCorner, style: .continuous))
        } else {
            Button {
                isEditing = true
            } label: {
                Image(systemName: "plus")
                    .font(.system(size: 13, weight: .semibold))
                    .frame(width: Self.collapsedWidth, height: Self.collapsedWidth)
                    .contentShape(Circle())
                    .liquidGlass(in: Circle(), interactive: true)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .focusEffectDisabled()
            .help("Add Lane")
            .accessibilityLabel("Add Lane")
            .padding(.top, 4)
        }
    }

    private func close() {
        name = ""
        isEditing = false
    }
}

private struct LaneWidthKey: EnvironmentKey {
    static let defaultValue = Board.laneWidth
}

extension EnvironmentValues {
    /// The width every lane uses right now, so the board fits the window when it can.
    var laneWidth: CGFloat {
        get { self[LaneWidthKey.self] }
        set { self[LaneWidthKey.self] = newValue }
    }
}
