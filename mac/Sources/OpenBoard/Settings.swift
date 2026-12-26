import AppKit
import OpenBoardCore
import SwiftUI

enum SettingKey {
    static let appearance = "appearance"
    static let accent = "accent"
    static let appIcon = "appIcon"
    static let appIconLook = "appIconLook"
    static let density = "cardDensity"
    static let showTaskID = "showTaskID"
    static let showPriority = "showPriority"
    static let showDueDate = "showDueDate"
    static let commitDestination = "commitDestination"
    static let showCommitDate = "showCommitDate"
    static let showLabels = "showLabels"
    static let showModule = "showModule"
    static let showBacklogColumn = "showBacklogColumn"
    static let foldedLanes = "foldedLanes"
    static let workLayout = "workLayout"
    static let doneWindow = "doneWindow"
    static let swimlanes = "swimlanes"
    static let launchPage = "launchPage"
    static let homeStyle = "homeStyle"
    static let homeShape = "homeShape"
    static let overviewStyle = "overviewStyle"
    static let tileArt = "tileArt"
    static let tilePictures = "tilePictures"
    static let tileColoring = "tileColoring"
    static let tileColors = "tileColors"
    static let tileColor = "tileColor"
    static let homeGroup = "homeGroup"
    static let lastProjectID = "lastProjectID"
    static let newTaskPosition = "newTaskPosition"
    static let confirmDeletes = "confirmDeletes"
    static let automaticBackups = "automaticBackups"
    static let backUpAttachments = "backUpAttachments"
    static let lastBackupAt = "lastBackupAt"
    static let settingsTab = "settingsTab"
    static let swipeBetweenProjects = "swipeBetweenProjects"
    static let themeTint = "themeTint"
    static let sidebarShowsPlanning = "sidebarShowsPlanning"
    static let sidebarWidth = "sidebarWidth"
    static let taskPanelWidth = "taskPanelWidth"
    static let foldedSidebarSections = "foldedSidebarSections"
    static let sidebarAutoHides = "sidebarAutoHides"
    static let cardStyle = "cardStyle"
    static let interfaceStyle = "interfaceStyle"
    static let pageFrame = "pageFrame"
    static let pageFrameWidth = "pageFrameWidth"
    static let pageCornerRadius = "pageCornerRadius"
    static let pageFrameInFullScreen = "pageFrameInFullScreen"

    static func registerDefaults(in defaults: UserDefaults) {
        defaults.register(defaults: [
            appearance: AppAppearance.system.rawValue,
            accent: AccentChoice.blue.rawValue,
            appIcon: AppIconStyle.standard.rawValue,
            appIconLook: AppIconLook.light.rawValue,
            density: CardDensity.comfortable.rawValue,
            showTaskID: true,
            showPriority: true,
            showDueDate: true,
            showCommitDate: true,
            commitDestination: CommitDestination.openboard.rawValue,
            showLabels: true,
            showModule: true,
            showBacklogColumn: true,
            foldedLanes: "",
            workLayout: WorkLayout.kanban.rawValue,
            doneWindow: DoneWindow.month.rawValue,
            swimlanes: SwimlaneGroup.none.rawValue,
            launchPage: LaunchPage.lastProject.rawValue,
            homeStyle: HomeStyle.standard.rawValue,
            homeShape: HomeShape.rounded.rawValue,
            overviewStyle: OverviewStyle.standard.rawValue,
            tileArt: TileArtStyle.pictures.rawValue,
            tileColoring: TileColoring.type.rawValue,
            homeGroup: HomeGroup.time.rawValue,
            newTaskPosition: NewTaskPosition.bottom.rawValue,
            confirmDeletes: true,
            automaticBackups: true,
            backUpAttachments: true,
            swipeBetweenProjects: true,
            themeTint: ThemeTint.window.rawValue,
            sidebarShowsPlanning: true,
            sidebarWidth: Sidebar.defaultWidth,
            taskPanelWidth: TaskPanel.defaultWidth,
            foldedSidebarSections: "",
            sidebarAutoHides: true,
            cardStyle: SurfaceStyle.glass.rawValue,
            interfaceStyle: SurfaceStyle.glass.rawValue,
            pageFrame: true,
            pageFrameWidth: PageFrame.defaultWidth,
            pageCornerRadius: PageFrame.defaultCornerRadius,
            pageFrameInFullScreen: FullScreenFrame.keep.rawValue,
        ])
    }
}

/// The lanes folded on the Kanban board, by id, so every project has its own.
struct FoldedLanes: RawRepresentable, Equatable {
    private(set) var ids: Set<String>

    init(rawValue: String = "") {
        ids = Set(rawValue.split(separator: ",").map(String.init))
    }

    var rawValue: String { ids.sorted().joined(separator: ",") }

    func contains(_ lane: Lane) -> Bool { ids.contains(lane.id) }

    mutating func set(_ lane: Lane, folded: Bool) {
        if folded { ids.insert(lane.id) } else { ids.remove(lane.id) }
    }
}

extension UserDefaults {
    func choice<Value: RawRepresentable>(_ key: String, default fallback: Value) -> Value where Value.RawValue == String {
        guard let raw = string(forKey: key) else { return fallback }
        return Value(rawValue: raw) ?? fallback
    }
}

enum AppAppearance: String, CaseIterable, Identifiable {
    case system, light, dark

    var id: Self { self }

    var title: String {
        switch self {
        case .system: "System"
        case .light: "Light"
        case .dark: "Dark"
        }
    }

    var nsAppearance: NSAppearance? {
        switch self {
        case .system: nil
        case .light: NSAppearance(named: .aqua)
        case .dark: NSAppearance(named: .darkAqua)
        }
    }
}

enum AccentChoice: String, CaseIterable, Identifiable {
    case system, indigo, blue, purple, pink, red, orange, green, teal, graphite

    var id: Self { self }

    var title: String {
        rawValue.prefix(1).uppercased() + rawValue.dropFirst()
    }

    /// `nil` follows the accent color chosen in System Settings.
    var color: Color? {
        switch self {
        case .system: nil
        case .indigo: .indigo
        case .blue: .blue
        case .purple: .purple
        case .pink: .pink
        case .red: .red
        case .orange: .orange
        case .green: .green
        case .teal: .teal
        case .graphite: .gray
        }
    }
}

enum CardDensity: String, CaseIterable, Identifiable {
    case comfortable, compact

    var id: Self { self }

    var title: String {
        switch self {
        case .comfortable: "Comfortable"
        case .compact: "Compact"
        }
    }

    var padding: CGFloat {
        self == .compact ? 8 : 12
    }

    var spacing: CGFloat {
        self == .compact ? 6 : 8
    }
}

enum DoneWindow: String, CaseIterable, Identifiable {
    case week, month, all

    var id: Self { self }

    var title: String {
        switch self {
        case .week: "Last 7 days"
        case .month: "Last 30 days"
        case .all: "All tasks"
        }
    }

    /// Done tasks completed before this moment are hidden from Done lanes.
    var cutoffMillis: Int64? {
        let days: Double? = switch self {
        case .week: 7
        case .month: 30
        case .all: nil
        }
        return days.map { Int64((Date.now.timeIntervalSince1970 - $0 * 86_400) * 1000) }
    }
}

/// How Home lays out the work of every project.
enum HomeStyle: String, CaseIterable, Identifiable {
    case day, week, focus, cards

    static let standard = HomeStyle.day

    var id: Self { self }

    var title: String {
        switch self {
        case .day: "Day"
        case .week: "Week"
        case .focus: "Focus"
        case .cards: "Cards"
        }
    }

    var symbol: String {
        switch self {
        case .day: "sun.max"
        case .week: "calendar"
        case .focus: "scope"
        case .cards: "rectangle.3.group"
        }
    }
}

/// How the Day page on Home groups the work: by when it is due, or by project.
enum HomeGroup: String, CaseIterable, Identifiable {
    case time, project

    var id: Self { self }

    var title: String {
        switch self {
        case .time: "When"
        case .project: "Project"
        }
    }
}

/// How a project's Overview tells how it is going.
enum OverviewStyle: String, CaseIterable, Identifiable {
    case tiles, map, story, cards

    static let standard = OverviewStyle.tiles

    var id: Self { self }

    var title: String {
        switch self {
        case .tiles: "Tiles"
        case .map: "Map"
        case .story: "Story"
        case .cards: "Cards"
        }
    }

    var symbol: String {
        switch self {
        case .tiles: "square.grid.3x3"
        case .map: "tablecells"
        case .story: "point.topleft.down.to.point.bottomright.curvepath"
        case .cards: "rectangle.3.group"
        }
    }
}

/// Whether the fields of color on Home and Overview have round corners and air around them, or fill the page to its edges.
enum HomeShape: String, CaseIterable, Identifiable {
    case rounded, full

    var id: Self { self }

    var title: String {
        switch self {
        case .rounded: "Rounded"
        case .full: "Edge to edge"
        }
    }

    var symbol: String {
        switch self {
        case .rounded: "rectangle.roundedtop"
        case .full: "rectangle.fill"
        }
    }
}

enum LaunchPage: String, CaseIterable, Identifiable {
    case home, lastProject

    var id: Self { self }

    var title: String {
        switch self {
        case .home: "Home"
        case .lastProject: "Last viewed project"
        }
    }
}

enum WorkLayout: String, CaseIterable, Identifiable {
    case kanban, list

    var id: Self { self }

    var title: String {
        switch self {
        case .kanban: "Kanban"
        case .list: "List"
        }
    }

    var symbol: String {
        switch self {
        case .kanban: "rectangle.split.3x1"
        case .list: "list.bullet"
        }
    }
}

enum SwimlaneGroup: String, CaseIterable, Identifiable {
    case none, module, priority, label

    var id: Self { self }

    var title: String {
        switch self {
        case .none: "None"
        case .module: "Module"
        case .priority: "Priority"
        case .label: "Label"
        }
    }
}

/// Solid, or Liquid Glass: board cards (Settings > Board), and the buttons, menus, and panels around
/// them (Settings > Appearance).
enum SurfaceStyle: String, CaseIterable, Identifiable {
    case solid, glass

    var id: Self { self }

    var title: String {
        switch self {
        case .solid: "Solid"
        case .glass: "Liquid Glass"
        }
    }
}


/// The themed frame around the content area, like Arc's page frame: the content sits on a rounded
/// card and the project's theme shows around it, continuing the sidebar's colors.
enum PageFrame {
    static let defaultWidth = 8.0
    static let defaultCornerRadius = 10.0
    static let widths = 2.0...16.0
    static let cornerRadii = 0.0...20.0
}

enum FullScreenFrame: String, CaseIterable, Identifiable {
    case keep, hide

    var id: Self { self }

    var title: String {
        switch self {
        case .keep: "Keep frame"
        case .hide: "Hide frame"
        }
    }
}

enum NewTaskPosition: String, CaseIterable, Identifiable {
    case top, bottom

    var id: Self { self }

    var title: String {
        switch self {
        case .top: "Top of the lane"
        case .bottom: "Bottom of the lane"
        }
    }
}

/// Applies the chosen accent and light or dark mode to a window's content.
struct Themed: ViewModifier {
    @AppStorage(SettingKey.accent) private var accent: AccentChoice = .blue
    @AppStorage(SettingKey.appearance) private var appearance: AppAppearance = .system

    func body(content: Content) -> some View {
        content
            .tint(accent.color)
            .onChange(of: appearance, initial: true) { NSApp.appearance = appearance.nsAppearance }
    }
}

enum CommitDestination: String, CaseIterable, Identifiable {
    case openboard, github, gitnav
    var id: Self { self }
    var title: String {
        switch self {
        case .openboard: "OpenBoard"
        case .github: "GitHub"
        case .gitnav: "GitNav"
        }
    }
}
