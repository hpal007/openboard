import AppKit
import SwiftUI

enum SettingsTab: String, CaseIterable {
    case general, appearance, sidebar, board, data, connectors, icon
}

/// The Settings window, laid out like System Settings: the panes in a sidebar with a search field
/// above them, the chosen pane on the right. Typing lists the matching settings (`SettingEntry`) by
/// pane; picking one, or Return for the first, opens its pane, scrolls to the row, and highlights it.
/// ⌘K hands over a setting the same way through `model.revealedSetting`.
struct SettingsView: View {
    let model: AppModel?
    @AppStorage(SettingKey.settingsTab) private var tab: SettingsTab = .general
    @ViewState private var query = ""
    /// The sidebar row: a pane's entry, or a search result's.
    @ViewState private var selection: String?
    /// The row being pointed out; it clears itself after a moment.
    @ViewState private var revealed: String?
    /// Bumped by ⌘F to put the keyboard in the search field.
    @ViewState private var searchFocusRequest = 0

    var body: some View {
        NavigationSplitView {
            sidebar
                .toolbar(removing: .sidebarToggle)
                .navigationSplitViewColumnWidth(min: 200, ideal: 200, max: 200)
        } detail: {
            ScrollViewReader { proxy in
                pane
                    .navigationTitle(tab.title)
                    // One surface under the title, like System Settings: no separate toolbar strip.
                    .toolbarBackgroundVisibility(.hidden, for: .windowToolbar)
                    .task(id: revealed) { await point(to: revealed, with: proxy) }
            }
        }
        .background(FixedSidebar())
        .background(SettingsWindowSetup())
        .background {
            Button("Search Settings") { searchFocusRequest += 1 }
                .keyboardShortcut("f")
                .opacity(0)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
        .background {
            // Esc clears a search first, then closes the window.
            Button("Close Settings") {
                if query.isEmpty { NSApp.keyWindow?.performClose(nil) } else { query = "" }
            }
            .keyboardShortcut(.cancelAction)
            .opacity(0)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
        .frame(minWidth: 720, idealWidth: 880, maxWidth: .infinity, minHeight: 380, idealHeight: 700, maxHeight: .infinity)
        .environment(\.revealedSetting, revealed)
        .onAppear { selection = SettingEntry.paneID(tab) }
        .onChange(of: selection) { open(selection) }
        .onChange(of: tab) { if query.isEmpty { selection = SettingEntry.paneID(tab) } }
        .onChange(of: query) { selection = query.isEmpty ? SettingEntry.paneID(tab) : nil }
        .onChange(of: model?.revealedSetting, initial: true) {
            guard let id = model?.revealedSetting else { return }
            query = ""
            selection = SettingEntry.paneID(SettingEntry.all.first { $0.id == id }?.pane ?? tab)
            open(id)
        }
    }

    private var results: [SettingEntry] {
        SettingEntry.matching(query).filter { !$0.isPane }
    }

    /// The search field stays put above the panes; only the list under it scrolls.
    private var sidebar: some View {
        VStack(spacing: 0) {
            SidebarSearchField(placeholder: String(localized: "Search"), text: $query, focusRequest: searchFocusRequest) {
                selection = results.first?.id
            }
            .padding(.horizontal, 10)
            .padding(.bottom, 8)
            paneList
        }
    }

    private var paneList: some View {
        List(selection: $selection) {
            if query.isEmpty {
                ForEach(SettingsTab.allCases, id: \.self) { pane in
                    Label(pane.title, systemImage: pane.symbol)
                        .tag(SettingEntry.paneID(pane))
                }
            } else {
                let matches = results
                ForEach(SettingsTab.allCases, id: \.self) { pane in
                    let found = matches.filter { $0.pane == pane }
                    if !found.isEmpty {
                        Section(pane.title) {
                            ForEach(found) { entry in
                                Text(entry.title)
                                    .tag(entry.id)
                            }
                        }
                    }
                }
            }
        }
        .overlay {
            if !query.isEmpty && results.isEmpty {
                ContentUnavailableView.search(text: query)
            }
        }
    }

    @ViewBuilder
    private var pane: some View {
        switch tab {
        case .general: GeneralSettings()
        case .appearance: AppearanceSettings()
        case .sidebar: SidebarSettings()
        case .board: BoardSettings()
        case .data: DataSettings(model: model)
        case .connectors: ConnectorsSettings(model: model)
        case .icon: IconSettings()
        }
    }

    /// Shows the pane of the entry `id`, and points out its row unless it is the pane itself.
    private func open(_ id: String?) {
        guard let id, let entry = SettingEntry.all.first(where: { $0.id == id }) else { return }
        tab = entry.pane
        if !entry.isPane { revealed = entry.id }
    }

    private func point(to id: String?, with proxy: ScrollViewProxy) async {
        guard let id else { return }
        do {
            // A pane chosen with the row appears in this same update; let it lay out first.
            try await Task.sleep(for: .milliseconds(80))
            withAnimation { proxy.scrollTo(id, anchor: .center) }
            try await Task.sleep(for: .seconds(1.6))
        } catch {
            return
        }
        withAnimation(.easeOut(duration: 0.4)) { revealed = nil }
        model?.revealedSetting = nil
    }
}

private struct GeneralSettings: View {
    @AppStorage(SettingKey.commitDestination) private var commitDestination: CommitDestination = .openboard
    @AppStorage(SettingKey.launchPage) private var launchPage: LaunchPage = .lastProject
    @AppStorage(SettingKey.newTaskPosition) private var newTaskPosition: NewTaskPosition = .bottom
    @AppStorage(SettingKey.confirmDeletes) private var confirmDeletes = true
    @ViewState private var language = Launch.language.chosen
    /// The choice when the pane opened, so the note about reopening shows only after a change.
    @ViewState private var languageBefore = Launch.language.chosen

    var body: some View {
        Form {
            Picker(selection: $language) {
                Text("System").tag(AppLanguage.system)
                Divider()
                ForEach(Launch.language.available, id: \.self) { Text(verbatim: AppLanguage.name(of: $0)).tag($0) }
            } label: {
                Text(SettingEntry.language.title)
                if language != languageBefore {
                    Text("Changes the next time OpenBoard opens.")
                }
            }
            .onChange(of: language) { Launch.language.chosen = language }
            .settingAnchor(.language)
            Picker(SettingEntry.launchPage.title, selection: $launchPage) {
                ForEach(LaunchPage.allCases) { Text($0.title).tag($0) }
            }
            .settingAnchor(.launchPage)
            Picker(SettingEntry.newTaskPosition.title, selection: $newTaskPosition) {
                ForEach(NewTaskPosition.allCases) { Text($0.title).tag($0) }
            }
            .settingAnchor(.newTaskPosition)
            Picker(SettingEntry.commitDestination.title, selection: $commitDestination) {
                ForEach(CommitDestination.allCases) { Text($0.title).tag($0) }
            }
            .settingAnchor(.commitDestination)
            Toggle(SettingEntry.confirmDeletes.title, isOn: $confirmDeletes)
                .settingAnchor(.confirmDeletes)
        }
        .formStyle(.grouped)
    }
}

private struct SidebarSettings: View {
    @AppStorage(SettingKey.themeTint) private var tint: ThemeTint = .window
    @AppStorage(SettingKey.swipeBetweenProjects) private var swipes = true
    @AppStorage(SettingKey.sidebarShowsPlanning) private var showsPlanning = true
    @AppStorage(SettingKey.sidebarAutoHides) private var autoHides = true

    var body: some View {
        Form {
            Section {
                Toggle(SettingEntry.sidebarAutoHides.title, isOn: $autoHides)
                    .settingAnchor(.sidebarAutoHides)
                Picker(SettingEntry.themeTint.title, selection: $tint) {
                    ForEach(ThemeTint.allCases) { Text($0.title).tag($0) }
                }
                .settingAnchor(.themeTint)
                Toggle(SettingEntry.swipeBetweenProjects.title, isOn: $swipes)
                    .settingAnchor(.swipeBetweenProjects)
                Toggle(SettingEntry.sidebarShowsPlanning.title, isOn: $showsPlanning)
                    .settingAnchor(.sidebarShowsPlanning)
            } footer: {
                Text("Each project has its own color, gradient, intensity, and grain in Project Settings. Pin tasks and modules to a project's page from their menus, and click a section title to fold it. Click a project's dot at the bottom of the sidebar, press ⌥⌘← or ⌥⌘→, or ⌃1 to ⌃9 to switch.")
                    .font(.caption)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }
}

private struct AppearanceSettings: View {
    @AppStorage(SettingKey.appearance) private var appearance: AppAppearance = .system
    @AppStorage(SettingKey.accent) private var accent: AccentChoice = .blue
    @AppStorage(SettingKey.interfaceStyle) private var interfaceStyle: SurfaceStyle = .glass
    @AppStorage(SettingKey.density) private var density: CardDensity = .comfortable
    @AppStorage(SettingKey.homeStyle) private var homeStyle: HomeStyle = .standard
    @AppStorage(SettingKey.homeShape) private var homeShape: HomeShape = .rounded
    @AppStorage(SettingKey.overviewStyle) private var overviewStyle: OverviewStyle = .standard

    var body: some View {
        Form {
            Picker(SettingEntry.appearance.title, selection: $appearance) {
                ForEach(AppAppearance.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .settingAnchor(.appearance)
            LabeledContent(SettingEntry.accent.title) {
                HStack(spacing: 8) {
                    ForEach(AccentChoice.allCases) { choice in
                        Button {
                            accent = choice
                        } label: {
                            Circle()
                                .fill(choice.color.map { AnyShapeStyle($0.gradient) } ?? AnyShapeStyle(.tint))
                                .overlay {
                                    if choice == .system {
                                        Circle().strokeBorder(.white.opacity(0.7), lineWidth: 1).padding(5)
                                    }
                                }
                                .frame(width: 18, height: 18)
                                .overlay {
                                    if accent == choice {
                                        Circle().strokeBorder(.primary.opacity(0.8), lineWidth: 2).padding(-3)
                                    }
                                }
                        }
                        .buttonStyle(.plain)
                        .help(choice == .system ? String(localized: "Use the system accent color") : choice.title)
                    }
                }
            }
            .settingAnchor(.accent)
            Picker(SettingEntry.interfaceStyle.title, selection: $interfaceStyle) {
                ForEach(SurfaceStyle.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .settingAnchor(.interfaceStyle)
            Picker(SettingEntry.homeStyle.title, selection: $homeStyle) {
                ForEach(HomeStyle.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .settingAnchor(.homeStyle)
            Picker(SettingEntry.overviewStyle.title, selection: $overviewStyle) {
                ForEach(OverviewStyle.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .settingAnchor(.overviewStyle)
            Picker(SettingEntry.homeShape.title, selection: $homeShape) {
                ForEach(HomeShape.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .settingAnchor(.homeShape)
            Picker(SettingEntry.density.title, selection: $density) {
                ForEach(CardDensity.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .settingAnchor(.density)
            PageFrameSection()
        }
        .formStyle(.grouped)
    }
}

/// The frame around the page: on or off, its width and corners, and full screen.
private struct PageFrameSection: View {
    @AppStorage(SettingKey.pageFrame) private var showsFrame = true
    @AppStorage(SettingKey.pageFrameWidth) private var frameWidth = PageFrame.defaultWidth
    @AppStorage(SettingKey.pageCornerRadius) private var cornerRadius = PageFrame.defaultCornerRadius
    @AppStorage(SettingKey.pageFrameInFullScreen) private var inFullScreen: FullScreenFrame = .keep

    var body: some View {
        Section {
            Toggle(SettingEntry.pageFrame.title, isOn: $showsFrame)
                .settingAnchor(.pageFrame)
            LabeledContent(SettingEntry.pageFrameWidth.title) {
                HStack {
                    Slider(value: $frameWidth, in: PageFrame.widths, step: 1)
                        .frame(width: 160)
                    Text("\(Int(frameWidth)) pt")
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                        .fixedSize()
                        .frame(minWidth: 40, alignment: .trailing)
                }
            }
            .disabled(!showsFrame)
            .settingAnchor(.pageFrameWidth)
            LabeledContent(SettingEntry.pageCornerRadius.title) {
                HStack {
                    Slider(value: $cornerRadius, in: PageFrame.cornerRadii, step: 1)
                        .frame(width: 160)
                    Text("\(Int(cornerRadius)) pt")
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                        .fixedSize()
                        .frame(minWidth: 40, alignment: .trailing)
                }
            }
            .disabled(!showsFrame)
            .settingAnchor(.pageCornerRadius)
            Picker(SettingEntry.pageFrameInFullScreen.title, selection: $inFullScreen) {
                ForEach(FullScreenFrame.allCases) { Text($0.title).tag($0) }
            }
            .disabled(!showsFrame)
            .settingAnchor(.pageFrameInFullScreen)
        } header: {
            Text(SettingEntry.pageFrameSection)
        } footer: {
            Text("The page sits on a rounded card with the project’s theme around it. ⌥⌘F turns the frame on or off.")
                .font(.caption)
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .foregroundStyle(.secondary)
        }
    }
}

private struct IconSettings: View {
    @AppStorage(SettingKey.appIconLook) private var look: AppIconLook = .light

    var body: some View {
        Form {
            Section {
                Picker(SettingEntry.appIconLook.title, selection: $look) {
                    ForEach(AppIconLook.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.segmented)
                .settingAnchor(.appIconLook)
                AppIconPicker(look: look)
                    .settingAnchor(.appIcon)
            } header: {
                Text(SettingEntry.appIconSection)
            } footer: {
                Text("The Dock icon changes right away and keeps its look in light and dark mode. Finder picks it up on the next build.")
                    .font(.caption)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }
}

private struct AppIconPicker: View {
    let look: AppIconLook
    @AppStorage(SettingKey.appIcon) private var appIcon: AppIconStyle = .standard

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 5), spacing: 12) {
            ForEach(AppIconStyle.allCases) { style in
                Button {
                    appIcon = style
                } label: {
                    VStack(spacing: 6) {
                        AppIconTile(style: style, isDark: look.isDark)
                            .frame(width: 52, height: 52)
                            .shadow(color: .black.opacity(0.15), radius: 2, y: 1)
                            .padding(4)
                            .overlay {
                                if appIcon == style {
                                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                                        .strokeBorder(.tint, lineWidth: 2.5)
                                }
                            }
                        Text(style.title)
                            .font(.caption)
                            .foregroundStyle(appIcon == style ? .primary : .secondary)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(appIcon == style ? .isSelected : [])
            }
        }
        .padding(.vertical, 4)
    }
}

struct CardPropertyToggles: View {
    @AppStorage(SettingKey.showTaskID) private var showsID = true
    @AppStorage(SettingKey.showPriority) private var showsPriority = true
    @AppStorage(SettingKey.showLabels) private var showsLabels = true
    @AppStorage(SettingKey.showDueDate) private var showsDueDate = true
    @AppStorage(SettingKey.showModule) private var showsModule = true

    var body: some View {
        Toggle(SettingEntry.showTaskID.title, isOn: $showsID)
            .settingAnchor(.showTaskID)
        Toggle(SettingEntry.showPriority.title, isOn: $showsPriority)
            .settingAnchor(.showPriority)
        Toggle(SettingEntry.showLabels.title, isOn: $showsLabels)
            .settingAnchor(.showLabels)
        Toggle(SettingEntry.showDueDate.title, isOn: $showsDueDate)
            .settingAnchor(.showDueDate)
        Toggle(SettingEntry.showModule.title, isOn: $showsModule)
            .settingAnchor(.showModule)
    }
}

private struct BoardSettings: View {
    @AppStorage(SettingKey.doneWindow) private var doneWindow: DoneWindow = .month
    @AppStorage(SettingKey.swimlanes) private var swimlanes: SwimlaneGroup = .none
    @AppStorage(SettingKey.showBacklogColumn) private var showsBacklog = true
    @AppStorage(SettingKey.cardStyle) private var cardStyle: SurfaceStyle = .glass

    var body: some View {
        Form {
            Section {
                Picker(SettingEntry.cardStyle.title, selection: $cardStyle) {
                    ForEach(SurfaceStyle.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.segmented)
                .settingAnchor(.cardStyle)
            } footer: {
                Text("Liquid Glass cards let the project's theme show through the board.")
                    .font(.caption)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .foregroundStyle(.secondary)
            }
            Section(SettingEntry.showOnCardsSection) {
                CardPropertyToggles()
            }
            Section {
                Toggle(SettingEntry.showBacklogColumn.title, isOn: $showsBacklog)
                    .settingAnchor(.showBacklogColumn)
                Picker(SettingEntry.swimlanes.title, selection: $swimlanes) {
                    ForEach(SwimlaneGroup.allCases) { Text($0.title).tag($0) }
                }
                .settingAnchor(.swimlanes)
            }
            Section {
                Picker(SettingEntry.doneWindow.title, selection: $doneWindow) {
                    ForEach(DoneWindow.allCases) { Text($0.title).tag($0) }
                }
                .settingAnchor(.doneWindow)
            } footer: {
                Text("Older finished tasks stay in your data and in exports; they are only hidden from the board.")
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }
}

private struct DataSettings: View {
    let model: AppModel?
    @AppStorage(SettingKey.automaticBackups) private var automaticBackups = true
    @AppStorage(SettingKey.backUpAttachments) private var backUpAttachments = true
    @AppStorage(SettingKey.lastBackupAt) private var lastBackupAt: Double = 0

    var body: some View {
        Form {
            if let model {
                Section {
                    LabeledContent(SettingEntry.dataFile.title) {
                        Text(model.storePath)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .textSelection(.enabled)
                            .foregroundStyle(.secondary)
                    }
                    .settingAnchor(.dataFile)
                    HStack {
                        Spacer()
                        Button("Show in Finder") {
                            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: model.storePath)])
                        }
                    }
                }
                Section {
                    Toggle(SettingEntry.automaticBackups.title, isOn: $automaticBackups)
                        .settingAnchor(.automaticBackups)
                    LabeledContent {
                        Toggle(SettingEntry.backUpAttachments.title, isOn: $backUpAttachments)
                            .labelsHidden()
                            // As the form draws its own rows' toggles.
                            .toggleStyle(.switch)
                            .controlSize(.mini)
                            .accessibilityHint(Self.attachmentsTip)
                    } label: {
                        HStack(spacing: 5) {
                            Text(SettingEntry.backUpAttachments.title)
                            InfoTip(text: Self.attachmentsTip)
                        }
                    }
                    .settingAnchor(.backUpAttachments)
                    LabeledContent(SettingEntry.lastBackup.title, value: lastBackupText)
                        .settingAnchor(.lastBackup)
                    HStack {
                        Spacer()
                        Button("Show Backups") {
                            let folder = Backups.folder(for: model.storePath)
                            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                            NSWorkspace.shared.open(folder)
                        }
                        Button("Back Up Now") { Backups.backUp(model: model) }
                    }
                } footer: {
                    Text("Backups are JSON exports kept next to your data. The newest \(Backups.kept) are kept.")
                        .foregroundStyle(.secondary)
                }
                Section {
                    HStack {
                        Text("Move your data to another Mac or keep a copy anywhere.")
                            .foregroundStyle(.secondary)
                        Spacer()
                        Button("Import…") { DataTransfer.importFile(into: model) }
                        Button("Export…") { DataTransfer.exportFile(from: model) }
                    }
                    .settingAnchor(.transfer)
                }
            } else {
                Text("Your data could not be opened.")
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }

    private static let attachmentsTip = String(localized: """
        Also copies your attached files to the Backups folder, so importing a backup brings back files you \
        deleted. The copy of a deleted file is kept until the last backup that includes it is removed.
        """)

    private var lastBackupText: String {
        guard lastBackupAt > 0 else { return String(localized: "Never") }
        return Date(timeIntervalSince1970: lastBackupAt).formatted(date: .abbreviated, time: .shortened)
    }
}

/// An ⓘ that explains a setting when the pointer rests on it, or at once on a click. Not `.help`: in a
/// form row's label macOS never shows that tooltip.
private struct InfoTip: View {
    let text: String
    @ViewState private var isHovered = false
    @ViewState private var isShown = false
    /// A click during this visit of the pointer decides; the pointer resting there no longer opens it.
    @ViewState private var wasClicked = false

    var body: some View {
        Button {
            wasClicked = true
            isShown.toggle()
        } label: {
            Image(systemName: "info.circle")
                .foregroundStyle(.secondary)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("More information")
        .onHover { isHovered = $0 }
        .task(id: isHovered) {
            if isHovered {
                try? await Task.sleep(for: .milliseconds(300))
                if Task.isCancelled || wasClicked { return }
            }
            wasClicked = false
            isShown = isHovered
        }
        .appKitPopover(isPresented: $isShown, arrowEdge: .bottom, fades: true) {
            Text(text)
                .frame(width: 280, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
                .padding(12)
        }
    }
}
