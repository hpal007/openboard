import OpenBoardCore
import SwiftUI

/// The window: the sidebar and the page side by side on one themed background. The page sits on a
/// rounded card with the theme showing around it (Arc's page frame), so the sidebar and the frame read
/// as one surface. The window has no title bar; the traffic lights sit over the sidebar.
struct ContentView: View {
    @Bindable var model: AppModel
    @AppStorage(SettingKey.sidebarWidth) private var sidebarWidth = Sidebar.defaultWidth
    @AppStorage(SettingKey.taskPanelWidth) private var taskPanelWidth = TaskPanel.defaultWidth
    @AppStorage(SettingKey.pageFrame) private var showsFrame = true
    @AppStorage(SettingKey.pageFrameWidth) private var frameWidth = PageFrame.defaultWidth
    @AppStorage(SettingKey.pageCornerRadius) private var cornerRadius = PageFrame.defaultCornerRadius
    @AppStorage(SettingKey.pageFrameInFullScreen) private var inFullScreen: FullScreenFrame = .keep
    @AppStorage(SettingKey.sidebarAutoHides) private var autoHides = true
    @Environment(\.openSettings) private var openSettings
    @ViewState private var isPeeking = false
    /// The peeking sidebar is settling into place after Show Sidebar; the one beside the page takes over
    /// once it's there.
    @ViewState private var isDocking = false
    @ViewState private var windowWidth: CGFloat = 0
    /// The theme's size behind the whole window, title bar included: the peeking sidebar draws it the same.
    @ViewState private var backgroundSize: CGSize = .zero

    private var inset: CGFloat {
        guard showsFrame, !(model.isFullScreen && inFullScreen == .hide) else { return 0 }
        return frameWidth.clamped(to: PageFrame.widths)
    }

    var body: some View {
        let inset = inset
        let width = sidebarWidth.clamped(to: Sidebar.widths)
        let panelWidths = TaskPanel.widths(room: windowWidth - (model.isSidebarVisible ? width : 0) - 2 * inset)
        ZStack(alignment: .leading) {
            HStack(spacing: 0) {
                if model.isSidebarVisible {
                    SidebarView(model: model)
                        .frame(width: width)
                        .overlay(alignment: .trailing) {
                            // On the page's left edge, where the line reads as the edge being dragged.
                            // The handle's trailing edge starts on the sidebar's; move its middle line
                            // past the frame onto the page's edge.
                            ResizeHandle(width: $sidebarWidth, widths: Sidebar.widths, verticalInset: inset + cornerRadius)
                                .offset(x: inset + ResizeHandle.hitWidth / 2)
                        }
                        // Already in view while it peeks: only the page moves.
                        .transition(isPeeking ? .identity : .move(edge: .leading))
                        .zIndex(1)
                }
                PageCard(model: model, inset: inset, cornerRadius: cornerRadius)
                if model.showsInspector, let task = model.selectedTask {
                    TaskPanel(model: model, task: task)
                        .frame(width: taskPanelWidth.clamped(to: panelWidths))
                        .overlay(alignment: .leading) {
                            // On the page's right edge, like the sidebar's handle on its left edge.
                            ResizeHandle(width: $taskPanelWidth, widths: panelWidths, edge: .leading, verticalInset: inset + cornerRadius)
                                .offset(x: -(inset + ResizeHandle.hitWidth / 2))
                        }
                        .transition(.move(edge: .trailing).combined(with: .opacity))
                }
            }
            .animation(.snappy(duration: 0.25), value: model.showsInspector)
            if isPeeking {
                PeekingSidebar(model: model, width: width, windowSize: backgroundSize, cornerRadius: cornerRadius, isDocking: isDocking) {
                    if !isDocking { isPeeking = false }
                }
                .transition(.move(edge: .leading).combined(with: .opacity))
                .zIndex(2)
            } else if !model.isSidebarVisible && autoHides {
                // A thin strip along the left edge: pointing at it slides the sidebar in, like Arc.
                Color.clear
                    .frame(width: 6)
                    .frame(maxHeight: .infinity)
                    .contentShape(Rectangle())
                    .onHover { if $0 { isPeeking = true } }
            }
            if let y = model.fullScreenLightsY {
                FullScreenLights(y: y)
                    .transition(.opacity)
                    .zIndex(3)
            }
        }
        .animation(.easeOut(duration: 0.15), value: model.fullScreenLightsY)
        .animation(.snappy(duration: 0.22), value: isPeeking)
        .onChange(of: model.isSidebarVisible) { _, isVisible in
            if isVisible && isPeeking {
                dockPeekingSidebar()
            } else {
                isPeeking = false
                isDocking = false
            }
        }
        // The traffic lights belong to the sidebar: they hide with it and come back while it peeks. In full
        // screen macOS shows them with the menu bar instead, so they stay there for it.
        .background(WindowControls(isHidden: !model.isSidebarVisible && !isPeeking && !model.isFullScreen))
        .background(MainWindowSetup { model.fullScreenLightsY = $0 })
        .background {
            WindowBackground(model: model)
                .onGeometryChange(for: CGSize.self) { $0.size } action: { backgroundSize = $0 }
        }
        .ignoresSafeArea()
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { windowWidth = $0 }
        .overlay {
            if model.isSearching {
                Color.black.opacity(0.18)
                    .ignoresSafeArea()
                    .onTapGesture { model.isSearching = false }
                    .transition(.opacity)
            }
        }
        .background(SearchPanelHost(isOpen: model.isSearching, defaults: model.defaults, close: { model.isSearching = false }) {
            SearchPalette(model: model, panel: $0, openSettings: { openSettings() })
        })
        .animation(.snappy(duration: 0.18), value: model.isSearching)
        // Only this window: another one of the app in full screen leaves the main window as it is.
        .background(FullScreenWatcher { model.isFullScreen = $0 })
        .sheet(item: $model.commitBeingViewed) { commit in
            CommitDetailSheet(commit: commit)
        }
        .sheet(item: $model.taskDraft) { draft in
            NewTaskSheet(model: model, draft: draft)
        }
        .sheet(item: Binding(
            get: { model.taskAddingLink.map(LinkedTask.init) },
            set: { model.taskAddingLink = $0?.task }
        )) { linked in
            AddLinkSheet(model: model, task: linked.task)
        }
        .sheet(item: Binding(
            get: { model.projectBeingEdited.map(EditedProject.init) },
            set: { model.projectBeingEdited = $0?.project }
        )) { edited in
            ProjectSettingsView(model: model, project: edited.project)
        }
        .modifier(PlanningEditors(model: model))
        .modifier(ProjectPrompts(model: model))
        .modifier(LanePrompts(model: model))
        .modifier(TaskAndErrorPrompts(model: model))
    }

    /// Moves the peeking sidebar onto the place of the one beside the page, then swaps them unseen.
    private func dockPeekingSidebar() {
        withAnimation(.snappy(duration: 0.28)) { isDocking = true }
        Task {
            try? await Task.sleep(for: .milliseconds(350))
            guard isDocking else { return }
            var swap = Transaction()
            swap.disablesAnimations = true
            withTransaction(swap) {
                isPeeking = false
                isDocking = false
            }
        }
    }
}

/// The glass capsule under the traffic lights in full screen, while the menu bar shows them. The buttons
/// are AppKit's, in a window above this one (`TrafficLights`).
private struct FullScreenLights: View {
    let y: CGFloat
    private static let height = 32.0
    private static let leading = 10.0

    var body: some View {
        Color.clear
            .frame(width: (TrafficLights.fullScreenX - Self.leading) * 2 + TrafficLights.spacing * 2, height: Self.height)
            .liquidGlass(in: Capsule())
            .padding(.leading, Self.leading)
            .padding(.top, y - Self.height / 2)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// The hidden sidebar, slid in over the page while the pointer is on it, with the traffic lights and
/// its own sidebar button. Leaving it slides it out, except while one of its popovers is open (the
/// project list, the theme editor): they are windows of their own, so the pointer on them is outside.
private struct PeekingSidebar: View {
    let model: AppModel
    let width: CGFloat
    let windowSize: CGSize
    let cornerRadius: Double
    let isDocking: Bool
    let dismiss: () -> Void
    private static let inset = 4.0
    @ViewState private var leaveTask: Task<Void, Never>?

    private var holdsPopover: Bool {
        model.isShowingProjectList || model.themeEditorProjectID != nil
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: isDocking ? 0 : max(10, cornerRadius), style: .continuous)
        let inset = isDocking ? 0 : Self.inset
        SidebarView(model: model, windowInset: inset)
            .frame(width: width)
            // The theme as it lies across the window, under the sidebar beside the page too, so a theme of two or
            // three colors keeps them when the sidebar docks.
            .background {
                Color.clear
                    .overlay(alignment: .topLeading) {
                        WindowBackground(model: model)
                            .frame(width: windowSize.width, height: windowSize.height)
                            .offset(x: -inset, y: -inset)
                    }
                    .clipShape(shape)
                    // Drawn as large as the window, but only the sidebar takes clicks and the pointer.
                    .contentShape(shape)
            }
            .clipShape(shape)
            .overlay(shape.strokeBorder(.separator.opacity(isDocking ? 0 : 0.7), lineWidth: 0.5))
            .shadow(color: .black.opacity(isDocking ? 0 : 0.25), radius: 18, y: 6)
            .padding(inset)
            .onAppear { model.isSidebarPeeking = true }
            .onDisappear {
                model.isSidebarPeeking = false
                leaveTask?.cancel()
            }
            .onHover { inside in
                leaveTask?.cancel()
                guard !inside else { return }
                leaveTask = Task {
                    // Not while one of its popovers is open, also one opened during the grace period: it goes
                    // once that closes. The grace period lets the pointer cross the gap to a popover or menu.
                    repeat {
                        while holdsPopover && !Task.isCancelled { try? await Task.sleep(for: .milliseconds(100)) }
                        try? await Task.sleep(for: .milliseconds(350))
                    } while holdsPopover && !Task.isCancelled
                    if !Task.isCancelled { dismiss() }
                }
            }
    }
}

enum Sidebar {
    static let defaultWidth = 250.0
    /// Wide enough for long names, never so wide it crowds the board.
    static let widths = 210.0...320.0
    /// Room for the traffic lights at the top left of the window.
    static let trafficLightsWidth = TrafficLights.center.x + TrafficLights.spacing * 2 + 7 + 12
    /// The row at the top of the sidebar that the traffic lights and the sidebar button share.
    static let titleBarRowHeight = TrafficLights.center.y * 2
}

/// The sidebar's material with the current project's theme over it, behind the whole window. Empty
/// parts of it (the frame around the page) drag the window, as a title bar would.
private struct WindowBackground: View {
    let model: AppModel
    @AppStorage(SettingKey.themeTint) private var tint: ThemeTint = .window
    @Environment(\.colorScheme) private var systemScheme

    var body: some View {
        ZStack {
            SidebarMaterial()
            if tint != .off {
                PagerBackground(model: model, isWash: false)
            }
        }
        .environment(\.colorScheme, model.spaceScheme(tint: tint) ?? systemScheme)
        .contentShape(Rectangle())
        .gesture(WindowDragGesture())
        .allowsWindowActivationEvents(true)
    }
}

/// The page: Home or a project, on a rounded card inset by the frame width. With the sidebar hidden the
/// card fills the window; the sidebar peeks in from the left edge.
private struct PageCard: View {
    @Bindable var model: AppModel
    let inset: CGFloat
    let cornerRadius: Double
    @AppStorage(SettingKey.themeTint) private var tint: ThemeTint = .window

    var body: some View {
        let card = RoundedRectangle(cornerRadius: inset > 0 ? cornerRadius.clamped(to: PageFrame.cornerRadii) : 0, style: .continuous)
        page
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background { cardFill }
            .clipShape(card)
            .overlay {
                if inset > 0 {
                    card.strokeBorder(.separator.opacity(0.7), lineWidth: 0.5)
                } else if model.isSidebarVisible {
                    HStack {
                        Rectangle().fill(.separator).frame(width: 1)
                        Spacer()
                    }
                }
            }
            .shadow(color: .black.opacity(inset > 0 ? 0.12 : 0), radius: 2, y: 1)
            .padding(inset)
    }

    @ViewBuilder
    private var page: some View {
        switch model.destination {
        case .project:
            if let project = model.selectedProject {
                ProjectView(model: model, project: project)
            }
        case .home, nil:
            HomeView(model: model)
        }
    }

    private var cardFill: some View {
        ZStack {
            Color(nsColor: .windowBackgroundColor)
            if tint == .window {
                PagerBackground(model: model, isWash: true)
            }
        }
    }
}

/// Drags a side column's inner edge (the sidebar's, the task panel's) to resize it. A thin line shows
/// where to grab while the pointer is on it or a drag is under way.
private struct ResizeHandle: View {
    /// How wide the area that takes the drag is; the line runs down its middle.
    static let hitWidth: CGFloat = 9
    @Binding var width: Double
    let widths: ClosedRange<Double>
    /// The column's edge the handle sits on: dragging away from the column widens it.
    var edge: HorizontalEdge = .trailing
    /// Keeps the line on the straight part of the page's edge, clear of its rounded corners.
    var verticalInset: CGFloat = 12
    @ViewState private var startWidth: Double?
    @ViewState private var isHovered = false

    var body: some View {
        let isActive = isHovered || startWidth != nil
        ZStack {
            Capsule()
                .fill(startWidth != nil ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary.opacity(0.6)))
                .frame(width: 2)
                .padding(.vertical, max(12, verticalInset))
                .opacity(isActive ? 1 : 0)
                .animation(.easeOut(duration: 0.15), value: isActive)
        }
        .frame(width: Self.hitWidth)
        .frame(maxHeight: .infinity)
        .contentShape(Rectangle())
        .pointerStyle(.columnResize)
        .onHover { isHovered = $0 }
        .gesture(
            DragGesture(minimumDistance: 1, coordinateSpace: .global)
                .onChanged { value in
                    let start = startWidth ?? width.clamped(to: widths)
                    startWidth = start
                    let delta = (edge == .trailing ? value.translation.width : -value.translation.width)
                        * NSUserInterfaceLayoutDirection.forward
                    width = (start + delta).clamped(to: widths)
                }
                .onEnded { _ in startWidth = nil }
        )
        .help(edge == .trailing ? "Drag to resize the sidebar" : "Drag to resize the panel")
    }
}

/// Shows or hides the sidebar (⌘S).
struct SidebarToggle: View {
    let model: AppModel

    var body: some View {
        Button {
            model.toggleSidebar()
        } label: {
            Image(systemName: "sidebar.leading")
        }
        .glassButton(circle: true)
        .controlSize(.small)
        .focusEffectDisabled()
        .focusable(false)
        .help(model.isSidebarVisible ? "Hide Sidebar (⌘S)" : "Show Sidebar (⌘S)")
    }
}

/// Opens Home, the page for all projects (⌘0).
struct HomeButton: View {
    let model: AppModel

    var body: some View {
        let isSelected = model.destination == .home
        Button {
            model.destination = .home
        } label: {
            Image(systemName: isSelected ? "house.fill" : "house")
        }
        .glassButton(circle: true)
        .controlSize(.small)
        .focusEffectDisabled()
        .focusable(false)
        .help("Home: all projects (⌘0)")
        .accessibilityLabel("Home")
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
}

/// The translucent material AppKit uses behind sidebars.
private struct SidebarMaterial: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = .sidebar
        view.blendingMode = .behindWindow
        view.state = .followsWindowActiveState
        return view
    }

    func updateNSView(_ view: NSVisualEffectView, context: Context) {}
}

private struct EditedProject: Identifiable {
    let project: Project
    var id: String { project.id }
}

private struct LinkedTask: Identifiable {
    let task: TaskItem
    var id: String { task.id }
}

func isPresent<Value>(_ model: AppModel, _ keyPath: ReferenceWritableKeyPath<AppModel, Value?>) -> Binding<Bool> {
    Binding(
        get: { model[keyPath: keyPath] != nil },
        set: { if !$0 { model[keyPath: keyPath] = nil } }
    )
}

private struct PlanningEditors: ViewModifier {
    @Bindable var model: AppModel

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: $model.isCreatingModule) {
                if let project = model.selectedProject {
                    ModuleEditor(model: model, module: ModuleEditor.blank(for: project), isNew: true)
                }
            }
            .sheet(item: $model.moduleBeingEdited) { module in
                ModuleEditor(model: model, module: module, isNew: false)
            }
    }
}

extension Module: Identifiable {}

private struct ProjectPrompts: ViewModifier {
    @Bindable var model: AppModel

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: $model.isManagingProjects) {
                ManageProjectsView(model: model)
            }
            .sheet(item: Binding(
                get: { model.archiveProjectID.flatMap(model.project(withID:)).map(EditedProject.init) },
                set: { model.archiveProjectID = $0?.project.id }
            )) { shown in
                ArchivedTasksView(model: model, project: shown.project)
            }
            .confirmationDialog(
                "Delete the “\(model.projectPendingDeletion?.name ?? "")” project?",
                isPresented: isPresent(model, \.projectPendingDeletion),
                presenting: model.projectPendingDeletion
            ) { project in
                Button("Delete Project", role: .destructive) { model.deleteProject(project) }
            } message: { _ in
                Text("Its lanes, labels, modules, and tasks are deleted too. You can’t undo this.")
            }
            .confirmationDialog(
                "Delete the “\(model.labelPendingDeletion?.name ?? "")” label?",
                isPresented: isPresent(model, \.labelPendingDeletion),
                presenting: model.labelPendingDeletion
            ) { label in
                Button("Delete Label", role: .destructive) { model.deleteLabel(label) }
            } message: { _ in
                Text("This removes the label from all tasks. The tasks are kept.")
            }
    }
}

private struct LanePrompts: ViewModifier {
    let model: AppModel
    @ViewState private var renamedLaneName = ""

    func body(content: Content) -> some View {
        content
            .alert("Rename Lane", isPresented: isPresent(model, \.laneBeingRenamed), presenting: model.laneBeingRenamed) { lane in
                TextField("Name", text: $renamedLaneName)
                Button("Rename") { model.renameLane(lane, to: renamedLaneName) }
                Button("Cancel", role: .cancel) {}
            }
            .onChange(of: model.laneBeingRenamed?.id) {
                renamedLaneName = model.laneBeingRenamed?.name ?? ""
            }
            .confirmationDialog(
                "Delete the “\(model.lanePendingDeletion?.name ?? "")” lane?",
                isPresented: isPresent(model, \.lanePendingDeletion),
                presenting: model.lanePendingDeletion
            ) { lane in
                Button("Delete Lane", role: .destructive) { model.deleteLane(lane) }
            } message: { lane in
                Text("Its tasks move to “\(model.laneReceivingTasks(from: lane)?.name ?? "")”.")
            }
    }
}

private struct TaskAndErrorPrompts: ViewModifier {
    let model: AppModel

    func body(content: Content) -> some View {
        content
            .confirmationDialog(
                "Delete “\(model.taskPendingDeletion?.title ?? "")”?",
                isPresented: isPresent(model, \.taskPendingDeletion),
                presenting: model.taskPendingDeletion
            ) { task in
                Button("Delete Task", role: .destructive) { model.deleteTask(task) }
            } message: { _ in
                Text("You can’t undo this. Turn off this question in Settings > General.")
            }
            .alert("Something Went Wrong", isPresented: isPresent(model, \.errorMessage), presenting: model.errorMessage) { _ in
                Button("OK") {}
            } message: { message in
                Text(message)
            }
            .alert(
                model.connectorAsking?.question?.title ?? "",
                isPresented: isPresent(model, \.connectorAsking),
                presenting: model.connectorAsking
            ) { connector in
                ForEach(connector.question?.choices ?? [], id: \.action) { choice in
                    Button(choice.label, role: choice.destructive ? .destructive : nil) {
                        Task { await model.answerConnector(connector, choice: choice) }
                    }
                }
                Button("Decide Later", role: .cancel) { model.putOffQuestion(connector) }
            } message: { connector in
                Text(connector.question?.message ?? "")
            }
    }
}
