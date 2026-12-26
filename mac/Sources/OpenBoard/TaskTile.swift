import CoreImage
import OpenBoardCore
import SwiftUI

// A work item as a small tile. Side by side they make a quilt of the project that says something in every
// part: the picture is the kind of work, its color too (or the module, or one color for all), and how much
// color it has is how far it is.

enum TileArtStyle: String, CaseIterable, Identifiable {
    case pictures, shapes
    var id: Self { self }
    var title: String { self == .pictures ? "Pictures" : "Shapes" }
}

enum TileColoring: String, CaseIterable, Identifiable {
    case type, module, single
    var id: Self { self }

    var title: String {
        switch self {
        case .type: "Type"
        case .module: "Module"
        case .single: "One Color"
        }
    }
}

/// A color for each kind of work, saved as hex colors in the order of `TaskKind.all`.
struct TileColors: RawRepresentable, Equatable {
    var hexes: [String]

    /// Ready-made sets: task, feature, improvement, bug. Bugs stay on the red side in all of them.
    static let sets: [(name: String, colors: TileColors)] = [
        ("Clear", TileColors(hexes: ["#3B82F6", "#9D5CF0", "#26AE60", "#EF4444"])),
        ("Bauhaus", TileColors(hexes: ["#2459A9", "#E0A100", "#2F8F83", "#D7372A"])),
        ("Candy", TileColors(hexes: ["#38A9E8", "#C65BD8", "#22B8A6", "#F0527E"])),
        ("Forest", TileColors(hexes: ["#4E7FA6", "#C98A1B", "#4B8F5B", "#B8463C"])),
        ("Sunset", TileColors(hexes: ["#6A63E8", "#F08A24", "#1FA5A0", "#E0325C"])),
        ("Soft", TileColors(hexes: ["#7C93B8", "#9C86B8", "#7FA58A", "#C27B77"])),
    ]
    static var standard: TileColors { sets[0].colors }

    init(hexes: [String]) { self.hexes = hexes }

    init?(rawValue: String) {
        let parts = rawValue.split(separator: ",").map(String.init)
        guard parts.count == TaskKind.all.count, parts.allSatisfy({ HSB(hex: $0) != nil }) else { return nil }
        hexes = parts
    }

    var rawValue: String { hexes.joined(separator: ",") }

    subscript(kind: TaskKind) -> HSB {
        get { HSB(hex: hexes[TaskKind.all.firstIndex(of: kind) ?? 0]) ?? HSB(hue: 0.6, saturation: 0.7, brightness: 0.9) }
        set { hexes[TaskKind.all.firstIndex(of: kind) ?? 0] = newValue.hex }
    }
}

/// How the tiles look, as chosen on the page.
struct TileLook: Equatable {
    var art = TileArtStyle.pictures
    var coloring = TileColoring.type
    var pictures = TilePictureChoice.standard
    var colors = TileColors.standard
    /// The one color for all; the project's own when it is `nil`.
    var single: HSB?

    /// The picture of an item: its number picks one of its kind's, and it keeps it. `nil` with shapes.
    func picture(_ kind: TaskKind, number: Int) -> TilePictures.Picture? {
        guard art == .pictures else { return nil }
        let names = pictures[kind]
        return TilePictures.picture(names[abs(number) % names.count])
    }
}

/// The color of every tile, worked out once, so drawing hundreds of them stays quick. Modules get neighbors of
/// the project's color, which keeps them one family.
struct TileTones {
    struct Tone {
        let color: Color
        /// The color as a field that white shapes stand out on.
        let field: Color
    }

    let look: TileLook
    private let modules: [String: Tone]
    private let kinds: [TaskKind: Tone]
    private let single: Tone
    private let quiet: Tone

    init(project: Project, modules: [Module], look: TileLook, in environment: EnvironmentValues) {
        self.look = look
        func make(_ color: Color) -> Tone { Tone(color: color, field: FieldColor(color, in: environment).base) }
        let resolved = Palette.color(project.color).resolve(in: environment)
        let base = HSB(Color(.sRGB, red: Double(resolved.red), green: Double(resolved.green), blue: Double(resolved.blue)))
        // A gray project stays gray.
        let strong = base.saturation < 0.12 ? base.saturation : min(1, max(base.saturation, 0.5))
        let tones = (0..<7).map { index in
            make(HSB(hue: (base.hue + Self.hueShift(index) + 1).truncatingRemainder(dividingBy: 1), saturation: strong, brightness: base.brightness).color)
        }
        self.modules = Dictionary(modules.enumerated().map { ($1.id, tones[$0 % 7]) }, uniquingKeysWith: { first, _ in first })
        kinds = Dictionary(uniqueKeysWithValues: TaskKind.all.map { ($0, make(look.colors[$0].color)) })
        single = make((look.single ?? base).color)
        // No module: the project's own color, quieter.
        quiet = make(HSB(hue: base.hue, saturation: base.saturation * 0.45, brightness: base.brightness * 0.92).color)
    }

    /// Steps away from the project's hue, nearest first, to either side.
    static func hueShift(_ index: Int) -> Double {
        let step = Double((index + 1) / 2) * 0.07
        return index.isMultiple(of: 2) ? step : -step
    }

    func tone(of task: TaskItem) -> Tone {
        switch look.coloring {
        case .type: tone(of: task.kind)
        case .single: single
        case .module: modules.isEmpty ? tone(of: task.kind) : task.moduleId.flatMap { modules[$0] } ?? quiet
        }
    }

    func tone(of kind: TaskKind) -> Tone { kinds[kind] ?? quiet }
    /// What a tile of that kind looks like when the color isn't by type.
    func sample(_ kind: TaskKind) -> Tone {
        switch look.coloring {
        case .type: tone(of: kind)
        case .single: single
        case .module: modules.isEmpty ? tone(of: kind) : modules.values.first ?? quiet
        }
    }

    func color(of task: TaskItem) -> Color { tone(of: task).color }
    func color(of kind: TaskKind) -> Color { tone(of: kind).color }
    func color(ofModule id: String?) -> Color { (id.flatMap { modules[$0] } ?? quiet).color }
}

/// Which pictures each kind of work gets, saved as names in the order of `TaskKind.all`. With more than one, the
/// items of a kind take turns, so a row of bugs isn't the same picture over and over.
struct TilePictureChoice: RawRepresentable, Equatable {
    private var names: [[String]]

    static let standard = TilePictureChoice(names: [
        ["memo", "clipboard", "pushpin"],
        ["rocket", "light_bulb", "wrapped_gift"],
        ["hammer_and_wrench", "gear", "magic_wand"],
        ["beetle", "honeybee", "bug"],
    ])

    private init(names: [[String]]) { self.names = names }

    init?(rawValue: String) {
        let known = Set(TilePictures.all)
        let parts = rawValue.split(separator: ",", omittingEmptySubsequences: false).map { $0.split(separator: "+").map(String.init).filter(known.contains) }
        guard parts.count == TaskKind.all.count, parts.allSatisfy({ !$0.isEmpty }) else { return nil }
        names = parts
    }

    var rawValue: String { names.map { $0.joined(separator: "+") }.joined(separator: ",") }

    subscript(kind: TaskKind) -> [String] { names[TaskKind.all.firstIndex(of: kind) ?? 0] }

    /// Adds a picture to a kind or takes it away. The last one stays.
    mutating func toggle(_ name: String, for kind: TaskKind) {
        let index = TaskKind.all.firstIndex(of: kind) ?? 0
        if let place = names[index].firstIndex(of: name) {
            if names[index].count > 1 { names[index].remove(at: place) }
        } else {
            names[index].append(name)
        }
    }
}

/// The pictures to choose from: Microsoft's Fluent Emoji (MIT), in `mac/Resources/TilePictures`.
enum TilePictures {
    static let all = [
        "memo", "clipboard", "pushpin", "paperclip", "open_book", "books", "package", "bookmark", "artist_palette", "alarm_clock",
        "rocket", "light_bulb", "wrapped_gift", "glowing_star", "sparkles", "gem_stone", "fire", "seedling", "puzzle_piece", "robot",
        "hammer_and_wrench", "gear", "magic_wand", "wrench", "chart_increasing", "high_voltage", "beetle", "honeybee", "bug", "lady_beetle",
    ]

    struct Picture {
        let color: Image
        let gray: Image
    }

    private static let context = CIContext()
    private static var loaded: [String: Picture] = [:]

    static func title(_ name: String) -> String {
        let words = name.replacingOccurrences(of: "_", with: " ")
        return words.prefix(1).uppercased() + words.dropFirst()
    }

    private static func url(_ name: String) -> URL? {
        Bundle.main.url(forResource: name, withExtension: "png", subdirectory: "TilePictures")
    }

    /// False when the app runs without its resources.
    static let isAvailable = all.allSatisfy { url($0) != nil }

    /// Read on first use, and kept.
    static func picture(_ name: String) -> Picture? {
        if let picture = loaded[name] { return picture }
        guard let url = url(name), let source = CIImage(contentsOf: url) else { return nil }
        // Without its colors, and still see-through around the edge.
        let faded = source.applyingFilter("CIColorControls", parameters: [kCIInputSaturationKey: 0])
        guard let color = context.createCGImage(source, from: source.extent),
              let gray = context.createCGImage(faded, from: source.extent) else { return nil }
        let picture = Picture(color: Image(decorative: color, scale: 2), gray: Image(decorative: gray, scale: 2))
        loaded[name] = picture
        return picture
    }
}

enum TileArt {
    /// The shapes of one tile in a unit square, the large one first.
    static let shapes: [TaskKind: [Path]] = Dictionary(uniqueKeysWithValues: TaskKind.all.map { ($0, make($0)) })

    private static func make(_ kind: TaskKind) -> [Path] {
        switch kind {
        case .task:
            // Two quarter circles in opposite corners.
            [quarter(CGPoint(x: 0, y: 0), 0.72, from: 0), quarter(CGPoint(x: 1, y: 1), 0.28, from: 180)]
        case .feature:
            // A leaf over the diagonal, and a dot beside it.
            [Path { path in
                path.move(to: .zero)
                path.addArc(center: CGPoint(x: 1, y: 0), radius: 1, startAngle: .degrees(180), endAngle: .degrees(90), clockwise: true)
                path.addArc(center: CGPoint(x: 0, y: 1), radius: 1, startAngle: .degrees(0), endAngle: .degrees(-90), clockwise: true)
                path.closeSubpath()
            }, Path(ellipseIn: CGRect(x: 0.72, y: 0.08, width: 0.2, height: 0.2))]
        case .improvement:
            // Two steps up.
            [triangle(CGPoint(x: 0, y: 1), CGPoint(x: 1, y: 1), CGPoint(x: 1, y: 0)), triangle(CGPoint(x: 0, y: 0.5), CGPoint(x: 0.5, y: 0.5), CGPoint(x: 0.5, y: 0))]
        case .bug:
            // A target.
            [Path { path in
                path.addEllipse(in: CGRect(x: 0.14, y: 0.14, width: 0.72, height: 0.72))
                path.addEllipse(in: CGRect(x: 0.29, y: 0.29, width: 0.42, height: 0.42))
            }, Path(ellipseIn: CGRect(x: 0.4, y: 0.4, width: 0.2, height: 0.2))]
        }
    }

    private static func quarter(_ corner: CGPoint, _ radius: CGFloat, from start: Double) -> Path {
        Path { path in
            path.move(to: corner)
            path.addArc(center: corner, radius: radius, startAngle: .degrees(start), endAngle: .degrees(start + 90), clockwise: false)
            path.closeSubpath()
        }
    }

    private static func triangle(_ a: CGPoint, _ b: CGPoint, _ c: CGPoint) -> Path {
        Path { path in
            path.addLines([a, b, c])
            path.closeSubpath()
        }
    }

    /// Draws the tile of `task` in `rect`. The item's number turns its shape or picks its picture, so neighbors
    /// differ but a tile never changes.
    static func draw(_ task: TaskItem, tone: TileTones.Tone, look: TileLook, in rect: CGRect, context: GraphicsContext, dimmed: Bool = false) {
        var context = context
        if dimmed { context.opacity = 0.2 }
        let side = rect.width
        let isLate = task.status != .done && (task.dueDate.map(Day.isOverdue) ?? false)
        draw(task.kind, task.status, number: Int(task.number), tone: tone, look: look, in: rect, context: context)
        let background = Color(nsColor: .windowBackgroundColor)
        if isLate {
            // A mark of its own: a red frame would hide on a red bug.
            let size = max(5, min(19, side * 0.24)), inset = max(1.5, side * 0.06)
            let badge = CGRect(x: rect.minX + inset, y: rect.minY + inset, width: size, height: size)
            context.fill(Path(ellipseIn: badge.insetBy(dx: -max(1, size * 0.11), dy: -max(1, size * 0.11))), with: .color(background))
            context.fill(Path(ellipseIn: badge), with: .color(.red))
            if size >= 11 {
                context.draw(Text(Image(systemName: "exclamationmark")).font(.system(size: size * 0.62, weight: .heavy)).foregroundStyle(.white),
                             at: CGPoint(x: badge.midX, y: badge.midY))
            }
        }
        if task.agentSession.holds, side >= 30 {
            let badge = CGRect(x: rect.maxX - 22, y: rect.minY + 5, width: 17, height: 17)
            context.fill(Path(ellipseIn: badge), with: .color(background))
            context.draw(Text(Image(systemName: "sparkles")).font(.system(size: 10, weight: .semibold)).foregroundStyle(Color.primary),
                         at: CGPoint(x: badge.midX, y: badge.midY))
        }
    }

    /// The tile without what marks a single item: late, or with an agent.
    static func draw(_ kind: TaskKind, _ status: TaskStatus, number: Int, tone: TileTones.Tone, look: TileLook, in rect: CGRect, context: GraphicsContext) {
        let frame = Path(roundedRect: rect, cornerRadius: min(12, rect.width * 0.16), style: .continuous)
        if let picture = look.picture(kind, number: number) {
            drawPicture(picture, status, tone: tone, frame: frame, in: rect, context: context)
        } else {
            drawShape(kind, status, number: number, tone: tone, frame: frame, in: rect, context: context)
        }
    }

    private static func drawPicture(_ picture: TilePictures.Picture, _ status: TaskStatus, tone: TileTones.Tone, frame: Path, in rect: CGRect, context: GraphicsContext) {
        var context = context
        let side = rect.width, color = tone.color
        switch status {
        case .done:
            context.fill(frame, with: .color(tone.field))
        case .doing:
            // Half full.
            context.fill(frame, with: .color(color.opacity(0.22)))
            var half = context
            half.clip(to: frame)
            half.fill(Path(CGRect(x: rect.minX, y: rect.midY, width: side, height: side / 2)), with: .color(color.opacity(0.62)))
        case .todo:
            context.fill(frame, with: .color(color.opacity(0.17)))
            if side >= 24 {
                context.stroke(Path(roundedRect: rect.insetBy(dx: 0.75, dy: 0.75), cornerRadius: min(11.5, side * 0.155), style: .continuous),
                               with: .color(color.opacity(0.6)), lineWidth: 1.5)
            }
        case .backlog:
            context.fill(frame, with: .color(Color.primary.opacity(0.05)))
            if side >= 24 {
                context.stroke(Path(roundedRect: rect.insetBy(dx: 0.75, dy: 0.75), cornerRadius: min(11.5, side * 0.155), style: .continuous),
                               with: .color(color.opacity(0.45)), style: StrokeStyle(lineWidth: 1.2, dash: [3.5, 3.5]))
            }
            context.opacity *= 0.55
        }
        let inset = side * 0.19
        context.draw(status == .backlog ? picture.gray : picture.color, in: rect.insetBy(dx: inset, dy: inset))
        if status == .done, side >= 30 {
            let size = max(12, min(20, side * 0.22))
            let badge = CGRect(x: rect.maxX - size - side * 0.06, y: rect.maxY - size - side * 0.06, width: size, height: size)
            context.fill(Path(ellipseIn: badge), with: .color(.white))
            context.draw(Text(Image(systemName: "checkmark")).font(.system(size: size * 0.5, weight: .heavy)).foregroundStyle(tone.field),
                         at: CGPoint(x: badge.midX, y: badge.midY))
        }
    }

    private static func drawShape(_ kind: TaskKind, _ status: TaskStatus, number: Int, tone: TileTones.Tone, frame: Path, in rect: CGRect, context: GraphicsContext) {
        let side = rect.width, color = tone.color
        let line = max(1, min(1.6, side * 0.03))
        switch status {
        case .done: context.fill(frame, with: .color(tone.field))
        case .doing: context.fill(frame, with: .color(color.opacity(0.24)))
        case .todo: context.fill(frame, with: .color(color.opacity(0.09)))
        case .backlog: context.fill(frame, with: .color(Color.primary.opacity(0.035)))
        }
        var layer = context
        layer.clip(to: frame)
        let turn = CGAffineTransform(translationX: -0.5, y: -0.5)
            .concatenating(CGAffineTransform(rotationAngle: CGFloat(number % 4) * .pi / 2))
            .concatenating(CGAffineTransform(scaleX: side, y: side))
            .concatenating(CGAffineTransform(translationX: rect.midX, y: rect.midY))
        for (index, shape) in (shapes[kind] ?? []).enumerated() {
            let path = shape.applying(turn)
            switch status {
            case .done:
                layer.fill(path, with: .color(index == 0 ? .white.opacity(0.34) : .white.opacity(0.9)), style: FillStyle(eoFill: true))
            case .doing:
                layer.fill(path, with: .color(index == 0 ? color : color.opacity(0.6)), style: FillStyle(eoFill: true))
            case .todo:
                layer.stroke(path, with: .color(color.opacity(0.95)), lineWidth: line)
            case .backlog:
                // Faint, but still in its color.
                layer.stroke(path, with: .color(color.opacity(0.38)), lineWidth: line)
            }
        }
    }
}

/// One tile on its own, for the legend and the editor of the look.
struct TileSwatch: View {
    let kind: TaskKind
    let status: TaskStatus
    let tone: TileTones.Tone
    let look: TileLook
    var side: CGFloat = 18

    var body: some View {
        Canvas { context, size in
            TileArt.draw(kind, status, number: 0, tone: tone, look: look, in: CGRect(origin: .zero, size: size), context: context)
        }
        .frame(width: side, height: side)
        .accessibilityHidden(true)
    }
}

/// Where the tiles go: as large as they can be in the width and height there is.
struct TileGrid: Equatable {
    let side: CGFloat
    let gap: CGFloat
    let columns: Int
    let count: Int

    init(count: Int, width: CGFloat, maxHeight: CGFloat = 250, largest: CGFloat = 116, comfortable: CGFloat = 60) {
        self.count = count
        let width = max(width, 40)
        var best: (side: CGFloat, gap: CGFloat, columns: Int) = (0, 3, 1)
        // As few rows as give tiles of a good size. With too many items for that, the largest tiles that fit.
        for rows in 1...max(1, min(count, 60)) {
            let columns = max(1, (count + rows - 1) / rows)
            let rough = width / CGFloat(columns)
            let gap: CGFloat = rough > 50 ? 6 : rough > 28 ? 4 : 2
            let across = (width - gap * CGFloat(columns - 1)) / CGFloat(columns)
            let down = (maxHeight - gap * CGFloat(rows - 1)) / CGFloat(rows)
            let side = min(largest, across, down)
            if side > best.side { best = (side, gap, columns) }
            if best.side >= comfortable { break }
        }
        if best.side < 10 {
            // Hundreds of items: small tiles, and the page scrolls.
            best = (10, 2, max(1, Int((width + 2) / 12)))
        } else if count > best.columns {
            // More than one row: a little smaller if needed, so the rows reach the edge.
            let columns = min(count, Int(((width + best.gap) / (best.side + best.gap)).rounded(.up)))
            best = (min(largest, (width - best.gap * CGFloat(columns - 1)) / CGFloat(columns)), best.gap, columns)
        }
        (side, gap, columns) = best
    }

    var height: CGFloat {
        let rows = max(1, (count + columns - 1) / columns)
        return CGFloat(rows) * (side + gap) - gap
    }

    func rect(_ index: Int) -> CGRect {
        CGRect(x: CGFloat(index % columns) * (side + gap), y: CGFloat(index / columns) * (side + gap), width: side, height: side)
    }

    func index(at point: CGPoint) -> Int? {
        let column = Int(floor(point.x / (side + gap))), row = Int(floor(point.y / (side + gap)))
        guard point.x >= 0, point.y >= 0, column < columns else { return nil }
        let index = row * columns + column
        return index < count && rect(index).contains(point) ? index : nil
    }
}
