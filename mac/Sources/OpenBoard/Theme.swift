import OpenBoardCore
import SwiftUI

/// Color tokens stored with projects and labels. Unknown tokens fall back to gray.
enum Palette {
    static let tokens = ["indigo", "blue", "teal", "green", "yellow", "orange", "red", "pink", "purple", "gray"]

    static func color(_ token: String) -> Color {
        switch token {
        case "indigo": .indigo
        case "blue": .blue
        case "teal": .teal
        case "green": .green
        case "yellow": .yellow
        case "orange": .orange
        case "red": .red
        case "pink": .pink
        case "purple": .purple
        default: .gray
        }
    }
}

enum ProjectIcons {
    /// Filled symbols for the Icon tab of `IconPicker`. Older projects may use outline names; any SF
    /// Symbol name still shows.
    static let all = [
        "star.fill", "bookmark.fill", "heart.fill", "flag.fill", "bolt.fill", "triangle.fill", "asterisk", "bell.fill",
        "lightbulb.fill", "square.on.circle.fill", "square.grid.2x2.fill", "circle.grid.3x3.fill",
        "square.stack.3d.up.fill", "cylinder.split.1x2.fill", "tray.fill", "square.on.square.fill",
        "folder.fill", "tray.full.fill", "calendar", "envelope.fill", "checkmark.square.fill", "doc.fill", "book.fill",
        "ellipsis.bubble.fill", "person.2.fill", "apple.terminal.fill", "wrench.and.screwdriver.fill", "square.fill",
        "oval.fill", "circle.fill", "moon.fill", "sun.max.fill", "globe.americas.fill", "leaf.fill", "cloud.fill",
        "pawprint.fill", "basket.fill", "gift.fill", "bed.double.fill", "fork.knife", "dumbbell.fill", "airplane",
        "music.note", "paintpalette.fill", "video.fill", "bandage.fill", "chevron.left.forwardslash.chevron.right",
        "baseball.fill", "house.fill", "briefcase.fill", "cart.fill", "camera.fill", "gamecontroller.fill",
        "graduationcap.fill", "sparkles", "chart.bar.fill", "paintbrush.fill", "building.2.fill", "car.fill",
        "figure.run", "brain.head.profile", "flame.fill", "tag.fill", "key.fill", "lock.fill", "mappin",
        "cup.and.saucer.fill", "scissors", "wand.and.stars", "puzzlepiece.fill", "trophy.fill", "target", "hammer.fill",
        "globe", "laptopcomputer", "iphone", "headphones", "film.fill", "photo.fill", "newspaper.fill",
        "cross.case.fill", "stethoscope", "pills.fill", "dollarsign.circle.fill", "creditcard.fill", "banknote.fill",
        "chart.pie.fill", "link", "server.rack", "cpu.fill", "antenna.radiowaves.left.and.right", "network",
        "shield.fill", "eye.fill", "hand.raised.fill", "atom", "flask.fill", "tree.fill", "mountain.2.fill", "snowflake",
        "drop.fill", "bicycle", "sailboat.fill", "tram.fill", "shippingbox.fill", "list.bullet.clipboard.fill",
        "pencil", "note.text", "bubble.left.and.bubble.right.fill", "phone.fill", "face.smiling.inverse",
    ]

    /// A project icon is an SF Symbol name or a single emoji.
    static func isEmoji(_ icon: String) -> Bool {
        guard let first = icon.unicodeScalars.first else { return false }
        return first.properties.isEmojiPresentation || (first.properties.isEmoji && first.value > 0x7F)
    }
}

/// A project icon on its own: the SF Symbol, or the emoji.
struct ProjectGlyph: View {
    let icon: String
    var size: CGFloat = 12

    var body: some View {
        if icon.isEmpty {
            // No icon (removed with the picker's trash): a dot, like Arc's spaces without one.
            Circle().frame(width: size * 0.6, height: size * 0.6)
        } else if ProjectIcons.isEmoji(icon) {
            Text(icon).font(.system(size: size * 1.15))
        } else {
            Image(systemName: icon)
                .font(.system(size: size, weight: .semibold))
        }
    }
}

struct ProjectTile: View {
    let icon: String
    var size: CGFloat = 20

    /// The project's symbol or emoji on its own, no colored tile behind it.
    var body: some View {
        Group {
            if ProjectIcons.isEmoji(icon) {
                Text(icon)
                    .font(.system(size: size * 0.7))
            } else {
                // No icon shows a folder here; the bottom bar shows a dot instead (`ProjectGlyph`).
                Image(systemName: icon.isEmpty ? "folder.fill" : icon)
                    .font(.system(size: size * 0.62, weight: .medium))
                    .foregroundStyle(.primary)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

extension TaskKind {
    static let all: [TaskKind] = [.task, .feature, .improvement, .bug]

    var title: String {
        switch self {
        case .task: String(localized: "Task")
        case .feature: String(localized: "Feature")
        case .improvement: String(localized: "Improvement")
        case .bug: String(localized: "Bug")
        }
    }

    var symbol: String {
        switch self {
        case .task: "checkmark.square"
        case .feature: "sparkles"
        case .improvement: "arrow.up.forward.square"
        case .bug: "ant"
        }
    }

    var color: Color {
        switch self {
        case .task: .blue
        case .feature: .indigo
        case .improvement: .green
        case .bug: .red
        }
    }
}

/// The small tinted tile in front of a task id that shows the work item type.
struct KindIcon: View {
    let kind: TaskKind
    var size: CGFloat = 16

    var body: some View {
        Image(systemName: kind.symbol)
            .font(.system(size: size * 0.62, weight: .semibold))
            .foregroundStyle(kind.color)
            .frame(width: size, height: size)
            .background(RoundedRectangle(cornerRadius: size * 0.25, style: .continuous).fill(kind.color.opacity(0.14)))
            .help(kind.title)
            .accessibilityLabel(kind.title)
    }
}

extension AgentSession {
    /// Working and blocked hold a task: no other agent can claim it.
    var holds: Bool { self == .working || self == .blocked }

    var title: String {
        switch self {
        case .none: String(localized: "None")
        case .working: String(localized: "Working")
        case .blocked: String(localized: "Blocked")
        case .idle: String(localized: "Idle")
        }
    }

    var symbol: String {
        switch self {
        case .blocked: "hand.raised"
        default: "sparkles"
        }
    }
}

/// Who holds a task: the agent's name on a chip, orange while it's blocked.
struct AgentChip: View {
    let task: TaskItem

    var body: some View {
        Chip {
            Image(systemName: task.agentSession.symbol)
                .foregroundStyle(task.agentSession == .blocked ? Color.orange : Color.secondary)
            Text(task.agent).lineLimit(1).foregroundStyle(.secondary)
        }
        .help("\(task.agent) · \(task.agentSession.title)")
        .accessibilityLabel("Agent \(task.agent), \(task.agentSession.title)")
    }
}

extension Priority {
    static let all: [Priority] = [.urgent, .high, .medium, .low, .noPriority]

    var title: String {
        switch self {
        case .urgent: String(localized: "Urgent")
        case .high: String(localized: "High")
        case .medium: String(localized: "Medium")
        case .low: String(localized: "Low")
        case .noPriority: String(localized: "No priority")
        }
    }
}

struct PriorityIcon: View {
    let priority: Priority

    var body: some View {
        Group {
            switch priority {
            case .urgent:
                Image(systemName: "exclamationmark.square.fill").foregroundStyle(.red)
            case .high:
                Image(systemName: "cellularbars", variableValue: 1).foregroundStyle(.orange)
            case .medium:
                Image(systemName: "cellularbars", variableValue: 0.67).foregroundStyle(.yellow)
            case .low:
                Image(systemName: "cellularbars", variableValue: 0.34).foregroundStyle(.blue)
            case .noPriority:
                Image(systemName: "minus").foregroundStyle(.tertiary)
            }
        }
        .help(priority.title)
        .accessibilityLabel(priority.title)
    }
}

/// A small bordered pill, the building block of card properties.
struct Chip<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        HStack(spacing: 4) { content }
            .font(.system(size: 11, weight: .medium))
            .padding(.horizontal, 6)
            .frame(height: 20)
            .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(.background.opacity(0.6)))
            .overlay(RoundedRectangle(cornerRadius: 5, style: .continuous).strokeBorder(.separator))
    }
}

struct LabelChip: View {
    let label: TaskLabel

    var body: some View {
        Chip {
            Circle()
                .fill(Palette.color(label.color))
                .frame(width: 7, height: 7)
            Text(label.name)
                .lineLimit(1)
                .foregroundStyle(.secondary)
        }
    }
}

extension View {
    /// Liquid Glass on macOS 26 and later (the regular material on macOS 15), or solid when Settings >
    /// Appearance > Interface style says so. `style` overrides the setting: board cards pass their own.
    func liquidGlass(
        in shape: some InsettableShape, interactive: Bool = false, tint: Color? = nil,
        isPressed: Bool = false, style: SurfaceStyle? = nil
    ) -> some View {
        modifier(GlassSurface(shape: shape, isInteractive: interactive, tint: tint, isPressed: isPressed, style: style))
    }

    /// A Liquid Glass capsule button on macOS 26 and later (`GlassCapsuleButtonStyle`), bordered before.
    /// Prominent, for a view's main action, makes the label bolder (and bordered-prominent before 26).
    /// Circle, for an icon-only label, makes it round.
    @ViewBuilder
    func glassButton(prominent: Bool = false, circle: Bool = false) -> some View {
        if #available(macOS 26, *) {
            buttonStyle(GlassCapsuleButtonStyle(prominent: prominent, isCircle: circle))
        } else {
            if prominent { buttonStyle(.borderedProminent) } else { buttonStyle(.bordered) }
        }
    }

    /// A menu shown as a glass button, like `glassButton()`.
    @ViewBuilder
    func glassMenu(prominent: Bool = false, circle: Bool = false) -> some View {
        if #available(macOS 26, *) {
            menuStyle(.button)
                .buttonStyle(GlassCapsuleButtonStyle(prominent: prominent, isCircle: circle))
                .menuIndicator(.hidden)
                .fixedSize()
        } else {
            menuStyle(.button)
                .buttonStyle(.bordered)
                .menuIndicator(.hidden)
                .fixedSize()
        }
    }
}

/// What `liquidGlass` puts behind a view: Liquid Glass, or solid like a solid board card (`CardSurface`):
/// the control background and a hairline around it, a little darker while pressed.
private struct GlassSurface<S: InsettableShape>: ViewModifier {
    let shape: S
    let isInteractive: Bool
    let tint: Color?
    let isPressed: Bool
    /// `nil` follows Settings > Appearance > Interface style.
    let style: SurfaceStyle?
    @AppStorage(SettingKey.interfaceStyle) private var interfaceStyle: SurfaceStyle = .glass

    func body(content: Content) -> some View {
        switch style ?? interfaceStyle {
        case .glass:
            #if canImport(SwiftUI, _version: 7.0)
            if #available(macOS 26, *) {
                content.glassEffect(Glass.regular.tint(tint).interactive(isInteractive), in: shape)
            } else {
                content.background(.regularMaterial, in: shape)
            }
            #else
            content.background(.regularMaterial, in: shape)
            #endif
        case .solid:
            // The hairline is the rim of a second fill, not a stroke: a cached window image
            // (`tools/snap.sh`) draws a stroked capsule's curves fainter than its straight runs.
            content
                .background(shape.inset(by: 1).fill(Color(nsColor: .controlBackgroundColor)))
                .background(shape.fill(.separator))
                .overlay {
                    if isPressed { shape.fill(Color.primary.opacity(0.08)) }
                }
        }
    }
}

/// A label on a capsule of Liquid Glass (the regular material before macOS 26), sized by the control
/// size. Icon-only labels come out round. The look of every glass button and glass menu in the app.
/// Prominent (a view's main action) is the same clear glass with a bolder label: no accent color.
struct GlassCapsule<Label: View>: View {
    var prominent = false
    var isPressed = false
    /// For icon-only labels: a circle as tall as the capsule would be.
    var isCircle = false
    @ViewBuilder let label: () -> Label
    @Environment(\.controlSize) private var controlSize
    @Environment(\.isEnabled) private var isEnabled

    private var height: CGFloat {
        switch controlSize {
        case .mini, .small: 24
        case .large, .extraLarge: 34
        default: 28
        }
    }

    var body: some View {
        label()
            .font((controlSize == .large || controlSize == .extraLarge ? Font.body : .callout).weight(prominent ? .semibold : .medium))
            .lineLimit(1)
            .foregroundStyle(Color.primary)
            .padding(.horizontal, isCircle ? 0 : height * 0.42)
            .frame(minWidth: height, minHeight: height)
            // A circle is exactly as wide as it is tall, whatever the label measures.
            .frame(width: isCircle ? height : nil, height: isCircle ? height : nil)
            .contentShape(Capsule())
            .liquidGlass(in: Capsule(), interactive: true, isPressed: isPressed)
            .opacity(isEnabled ? 1 : 0.45)
            .scaleEffect(isPressed ? 0.97 : 1)
    }
}

/// Buttons as `GlassCapsule`s. Use `glassButton()`, which keeps bordered buttons before macOS 26.
struct GlassCapsuleButtonStyle: ButtonStyle {
    var prominent = false
    var isCircle = false

    func makeBody(configuration: Configuration) -> some View {
        GlassCapsule(prominent: prominent, isPressed: configuration.isPressed, isCircle: isCircle) { configuration.label }
            .animation(.snappy(duration: 0.15), value: configuration.isPressed)
    }
}

/// A row of choices on a glass capsule, the chosen one on an accent thumb that slides between them:
/// the task panel's Details and History, the icon picker's Symbols and Emoji.
struct GlassTabs<Value: Hashable>: View {
    @Binding var selection: Value
    let options: [(value: Value, title: String)]
    @Namespace private var thumb

    var body: some View {
        HStack(spacing: 0) {
            ForEach(options, id: \.value) { option in
                let isSelected = option.value == selection
                Button {
                    withAnimation(.snappy(duration: 0.25)) { selection = option.value }
                } label: {
                    Text(option.title)
                        .font(.callout.weight(.medium))
                        .foregroundStyle(isSelected ? Color.white : Color.primary)
                        .frame(maxWidth: .infinity)
                        .frame(height: 22)
                        .background {
                            if isSelected {
                                Capsule().fill(Color.accentColor).matchedGeometryEffect(id: "thumb", in: thumb)
                            }
                        }
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
        }
        .padding(2)
        .liquidGlass(in: Capsule(), interactive: true)
        .accessibilityElement(children: .contain)
    }
}

/// A date on a glass capsule; a click opens a calendar beside it, with Today and No Due Date.
struct GlassDatePicker: View {
    @Binding var day: String?
    @ViewState private var isPicking = false

    var body: some View {
        Button {
            isPicking = true
        } label: {
            HStack(spacing: 5) {
                Text(day.map(Day.label(for:)) ?? String(localized: "None"))
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(.secondary)
            }
        }
        .glassButton()
        .controlSize(.small)
        .accessibilityLabel("Due date")
        // To the left: the date sits at the panel's right edge, so below would run off the window.
        .appKitPopover(isPresented: $isPicking, arrowEdge: .leading) {
            VStack(spacing: 10) {
                DatePicker("Due date", selection: date, displayedComponents: .date)
                    .datePickerStyle(.graphical)
                    .labelsHidden()
                HStack {
                    Button("Today") { pick(Day.today) }
                    Spacer()
                    if day != nil {
                        Button("No Due Date") { pick(nil) }
                    }
                }
                .glassButton()
                .controlSize(.small)
            }
            .padding(12)
            .frame(width: 250)
        }
    }

    private var date: Binding<Date> {
        Binding(get: { Day.date(from: day) ?? .now }, set: { day = Day.string(from: $0) })
    }

    private func pick(_ newDay: String?) {
        day = newDay
        isPicking = false
    }
}
