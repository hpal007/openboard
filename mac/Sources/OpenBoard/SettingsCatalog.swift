import SwiftUI

extension SettingsTab {
    var title: String {
        switch self {
        case .general: String(localized: "General")
        case .appearance: String(localized: "Appearance")
        case .sidebar: String(localized: "Sidebar")
        case .board: String(localized: "Board")
        case .data: String(localized: "Data")
        case .connectors: String(localized: "Connectors")
        case .icon: String(localized: "Icon")
        }
    }

    var symbol: String {
        switch self {
        case .general: "gearshape"
        case .appearance: "paintpalette"
        case .sidebar: "sidebar.leading"
        case .board: "rectangle.split.3x1"
        case .data: "externaldrive"
        case .connectors: "puzzlepiece.extension"
        case .icon: "app.dashed"
        }
    }
}

/// A control in the Settings window as search sees it. ⌘K lists the matches under Settings and opens
/// the pane with the control highlighted (`AppModel.revealedSetting`, `settingAnchor`). The window
/// takes its labels from here, so a result reads the same as the control it points to.
struct SettingEntry: Identifiable {
    let id: String
    let pane: SettingsTab
    let title: String
    var section: String?
    /// Words people search for that the title lacks: synonyms and the control's option names.
    var keywords = ""

    var isPane: Bool { id == Self.paneID(pane) }

    static func paneID(_ pane: SettingsTab) -> String { "pane-\(pane.rawValue)" }

    /// Where the control lives, as the result shows it: "Appearance › Page frame".
    var location: String {
        [pane.title, section].compactMap(\.self).joined(separator: " › ")
    }

    /// The settings matching `query`: every word must start a word of the title, section, or keywords.
    /// Matches in the title come first. There are about 30 entries, so a scan per keystroke is enough.
    static func matching(_ query: String) -> [SettingEntry] {
        let words = Self.words(in: query)
        guard !words.isEmpty else { return [] }
        let found = all.filter { matches(words, in: $0.title + " " + ($0.section ?? "") + " " + $0.keywords) }
        let inTitle = found.filter { matches(words, in: $0.title) }
        return inTitle + found.filter { entry in !inTitle.contains { $0.id == entry.id } }
    }

    private static func matches(_ words: [String], in text: String) -> Bool {
        let haystack = Self.words(in: text)
        return words.allSatisfy { word in haystack.contains { $0.hasPrefix(word) } }
    }

    private static func words(in text: String) -> [String] {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
            .split(whereSeparator: { !$0.isLetter && !$0.isNumber })
            .map(String.init)
    }
}

extension SettingEntry {
    static let pageFrameSection = String(localized: "Page frame")
    static let showOnCardsSection = String(localized: "Show on cards")
    static let appIconSection = String(localized: "App icon")

    private static func options<Option: CaseIterable>(_ type: Option.Type, _ title: (Option) -> String) -> String {
        type.allCases.map(title).joined(separator: " ")
    }

    // General
    static let language = SettingEntry(
        id: SettingKey.language, pane: .general, title: String(localized: "Language"),
        keywords: "language translation locale " + Launch.language.available.map { AppLanguage.name(of: $0) }.joined(separator: " "))
    static let launchPage = SettingEntry(
        id: SettingKey.launchPage, pane: .general, title: String(localized: "Open at launch"),
        keywords: "start startup open " + options(LaunchPage.self, \.title))
    static let newTaskPosition = SettingEntry(
        id: SettingKey.newTaskPosition, pane: .general, title: String(localized: "Add new tasks to the"),
        keywords: "new work item task position order " + options(NewTaskPosition.self, \.title))
    static let commitDestination = SettingEntry(
        id: SettingKey.commitDestination, pane: .general, title: String(localized: "Open commits in"),
        keywords: "git repository github gitnav viewer")
    static let confirmDeletes = SettingEntry(
        id: SettingKey.confirmDeletes, pane: .general, title: String(localized: "Ask before deleting tasks"),
        keywords: "confirm delete warning alert")

    // Appearance
    static let appearance = SettingEntry(
        id: SettingKey.appearance, pane: .appearance, title: String(localized: "Theme"),
        keywords: "appearance mode dark light night system")
    static let accent = SettingEntry(
        id: SettingKey.accent, pane: .appearance, title: String(localized: "Accent color"),
        keywords: "colour tint highlight " + options(AccentChoice.self, \.title))
    static let interfaceStyle = SettingEntry(
        id: SettingKey.interfaceStyle, pane: .appearance, title: String(localized: "Interface style"),
        keywords: "buttons panels glass solid transparent " + options(SurfaceStyle.self, \.title))
    static let homeStyle = SettingEntry(
        id: SettingKey.homeStyle, pane: .appearance, title: String(localized: "Home page"),
        keywords: "start overview dashboard today layout " + options(HomeStyle.self, \.title))
    static let overviewStyle = SettingEntry(
        id: SettingKey.overviewStyle, pane: .appearance, title: String(localized: "Project overview"),
        keywords: "progress timeline modules layout " + options(OverviewStyle.self, \.title))
    static let homeShape = SettingEntry(
        id: SettingKey.homeShape, pane: .appearance, title: String(localized: "Shapes on Home and Overview"),
        keywords: "corners round curved full bleed " + options(HomeShape.self, \.title))
    static let density = SettingEntry(
        id: SettingKey.density, pane: .appearance, title: String(localized: "Card density"),
        keywords: "spacing size " + options(CardDensity.self, \.title))
    static let pageFrame = SettingEntry(
        id: SettingKey.pageFrame, pane: .appearance, title: String(localized: "Frame around the page"), section: pageFrameSection,
        keywords: "border inset window show hide")
    static let pageFrameWidth = SettingEntry(
        id: SettingKey.pageFrameWidth, pane: .appearance, title: String(localized: "Frame width"), section: pageFrameSection,
        keywords: "border margin inset size")
    static let pageCornerRadius = SettingEntry(
        id: SettingKey.pageCornerRadius, pane: .appearance, title: String(localized: "Page corners"), section: pageFrameSection,
        keywords: "corner radius rounded round")
    static let pageFrameInFullScreen = SettingEntry(
        id: SettingKey.pageFrameInFullScreen, pane: .appearance, title: String(localized: "In full screen"), section: pageFrameSection,
        keywords: "fullscreen " + options(FullScreenFrame.self, \.title))

    // Sidebar
    static let sidebarAutoHides = SettingEntry(
        id: SettingKey.sidebarAutoHides, pane: .sidebar, title: String(localized: "Show the hidden sidebar when pointing at the left edge"),
        keywords: "peek hover auto hide reveal mouse")
    static let themeTint = SettingEntry(
        id: SettingKey.themeTint, pane: .sidebar, title: String(localized: "Project theme"),
        keywords: "color colour tint gradient " + options(ThemeTint.self, \.title))
    static let swipeBetweenProjects = SettingEntry(
        id: SettingKey.swipeBetweenProjects, pane: .sidebar, title: String(localized: "Switch projects with a two-finger swipe or the mouse's back and forward buttons"),
        keywords: "trackpad gesture space mouse button back forward")
    static let sidebarShowsPlanning = SettingEntry(
        id: SettingKey.sidebarShowsPlanning, pane: .sidebar, title: String(localized: "Show modules and labels"),
        keywords: "planning hide")

    // Board
    static let cardStyle = SettingEntry(
        id: SettingKey.cardStyle, pane: .board, title: String(localized: "Cards"),
        keywords: "card style glass solid transparent " + options(SurfaceStyle.self, \.title))
    static let showTaskID = SettingEntry(
        id: SettingKey.showTaskID, pane: .board, title: String(localized: "Type and ID"), section: showOnCardsSection,
        keywords: "card identifier kind")
    static let showPriority = SettingEntry(
        id: SettingKey.showPriority, pane: .board, title: String(localized: "Priority"), section: showOnCardsSection, keywords: "card")
    static let showLabels = SettingEntry(
        id: SettingKey.showLabels, pane: .board, title: String(localized: "Labels"), section: showOnCardsSection, keywords: "card tags")
    static let showDueDate = SettingEntry(
        id: SettingKey.showDueDate, pane: .board, title: String(localized: "Due date"), section: showOnCardsSection,
        keywords: "card deadline")
    static let showModule = SettingEntry(
        id: SettingKey.showModule, pane: .board, title: String(localized: "Module"), section: showOnCardsSection, keywords: "card")
    static let showBacklogColumn = SettingEntry(
        id: SettingKey.showBacklogColumn, pane: .board, title: String(localized: "Show the Backlog as the first Kanban column"),
        keywords: "lane hide")
    static let doneWindow = SettingEntry(
        id: SettingKey.doneWindow, pane: .board, title: String(localized: "Done lanes show"),
        keywords: "finished completed hide old " + options(DoneWindow.self, \.title))
    static let swimlanes = SettingEntry(
        id: SettingKey.swimlanes, pane: .board, title: String(localized: "Swimlanes"),
        keywords: "group row kanban " + options(SwimlaneGroup.self, \.title))

    // Data
    static let dataFile = SettingEntry(
        id: "dataFile", pane: .data, title: String(localized: "Data file"),
        keywords: "location path folder sqlite database storage show in finder")
    static let automaticBackups = SettingEntry(
        id: SettingKey.automaticBackups, pane: .data, title: String(localized: "Back up automatically every day"),
        keywords: "backup daily")
    static let backUpAttachments = SettingEntry(
        id: SettingKey.backUpAttachments, pane: .data, title: String(localized: "Include attachments in backups"),
        keywords: "attached files images copy restore")
    static let lastBackup = SettingEntry(
        id: SettingKey.lastBackupAt, pane: .data, title: String(localized: "Last backup"),
        keywords: "back up now backups show restore")
    static let transfer = SettingEntry(
        id: "transfer", pane: .data, title: String(localized: "Import and export"),
        keywords: "json move copy another mac migrate")

    // Icon
    static let appIconLook = SettingEntry(
        id: SettingKey.appIconLook, pane: .icon, title: String(localized: "Look"), section: appIconSection,
        keywords: "dock icon " + options(AppIconLook.self, \.title))
    static let appIcon = SettingEntry(
        id: SettingKey.appIcon, pane: .icon, title: String(localized: "App icon"), section: appIconSection,
        keywords: "dock style " + options(AppIconStyle.self, \.title))

    /// Every pane, every control, then the installed connectors' settings, in window order.
    static var all: [SettingEntry] { fixed + connectorEntries }

    /// Each installed connector's settings, so search and ⌘K find "GitHub token". Set when the
    /// connectors load (`AppModel.reloadConnectors`).
    static var connectorEntries: [SettingEntry] = []

    /// The id of a connector's setting row.
    static func connectorID(_ connector: String, _ key: String) -> String { "connector.\(connector).\(key)" }

    private static let fixed: [SettingEntry] = SettingsTab.allCases.map { pane in
        SettingEntry(id: paneID(pane), pane: pane, title: String(localized: "\(pane.title) Settings"), keywords: "preferences")
    } + [
        language, launchPage, newTaskPosition, commitDestination, confirmDeletes,
        appearance, accent, interfaceStyle, homeStyle, overviewStyle, homeShape, density, pageFrame, pageFrameWidth, pageCornerRadius, pageFrameInFullScreen,
        sidebarAutoHides, themeTint, swipeBetweenProjects, sidebarShowsPlanning,
        cardStyle, showTaskID, showPriority, showLabels, showDueDate, showModule, showBacklogColumn, swimlanes, doneWindow,
        dataFile, automaticBackups, backUpAttachments, lastBackup, transfer,
        appIconLook, appIcon,
    ]
}

private struct RevealedSettingKey: EnvironmentKey {
    static let defaultValue: String? = nil
}

extension EnvironmentValues {
    /// The setting the Settings window is pointing out, from `AppModel.revealedSetting`.
    var revealedSetting: String? {
        get { self[RevealedSettingKey.self] }
        set { self[RevealedSettingKey.self] = newValue }
    }
}

extension View {
    /// Marks the row of `entry`, so search can scroll to it and point it out with a short highlight.
    func settingAnchor(_ entry: SettingEntry) -> some View {
        modifier(SettingAnchor(id: entry.id))
            .id(entry.id)
    }

    /// The same for a row made at run time, such as a connector's setting.
    func settingAnchor(id: String) -> some View {
        modifier(SettingAnchor(id: id))
            .id(id)
    }
}

private struct SettingAnchor: ViewModifier {
    let id: String
    @Environment(\.revealedSetting) private var revealed

    func body(content: Content) -> some View {
        content.background {
            if revealed == id {
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(.tint.opacity(0.2))
                    .padding(.horizontal, -6)
                    .padding(.vertical, -4)
                    .transition(.opacity)
            }
        }
    }
}
