import CoreImage
import OpenBoardCore
import SwiftUI

// A work item as a small tile. Side by side they make a quilt of the project that says something in every
// part: the picture is the kind of work, its color too (or the module, or one color for all), and how much
// color it has is how far it is.

enum TileArtStyle: String, CaseIterable, Identifiable {
    case pictures, shapes
    var id: Self { self }
    var title: String { self == .pictures ? String(localized: "Pictures") : String(localized: "Shapes") }
}

enum TileColoring: String, CaseIterable, Identifiable {
    case type, module, single
    var id: Self { self }

    var title: String {
        switch self {
        case .type: String(localized: "Type")
        case .module: String(localized: "Module")
        case .single: String(localized: "One Color")
        }
    }
}

/// A color for each kind of work, saved as hex colors in the order of `TaskKind.all`.
struct TileColors: RawRepresentable, Equatable {
    var hexes: [String]

    /// Ready-made sets: task, feature, improvement, bug. Bugs stay on the red side in all of them.
    static let sets: [(name: String, colors: TileColors)] = [
        (String(localized: "Clear (colors)", defaultValue: "Clear"), TileColors(hexes: ["#3B82F6", "#9D5CF0", "#26AE60", "#EF4444"])),
        (String(localized: "Bauhaus"), TileColors(hexes: ["#2459A9", "#E0A100", "#2F8F83", "#D7372A"])),
        (String(localized: "Candy"), TileColors(hexes: ["#38A9E8", "#C65BD8", "#22B8A6", "#F0527E"])),
        (String(localized: "Forest"), TileColors(hexes: ["#4E7FA6", "#C98A1B", "#4B8F5B", "#B8463C"])),
        (String(localized: "Sunset"), TileColors(hexes: ["#6A63E8", "#F08A24", "#1FA5A0", "#E0325C"])),
        (String(localized: "Soft"), TileColors(hexes: ["#7C93B8", "#9C86B8", "#7FA58A", "#C27B77"])),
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

    /// The picture of an item: its turn among its kind's items picks one of its kind's. `nil` with shapes.
    func picture(_ kind: TaskKind, turn: Int) -> TilePictures.Picture? {
        pictureName(kind, turn: turn).flatMap(TilePictures.picture)
    }

    func pictureName(_ kind: TaskKind, turn: Int) -> String? {
        guard art == .pictures else { return nil }
        let names = pictures[kind]
        return names[abs(turn) % names.count]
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
    /// Per kind, in the order of `TaskKind.all`: the picture of One Picture, the ones of Take Turns, and which
    /// of the two shows. Each keeps its pictures while the other one is chosen.
    private var ones: [String]
    private var lists: [[String]]
    private var turns: [Bool]

    static let standard = TilePictureChoice(lists: [
        ["memo", "clipboard", "pushpin"],
        ["rocket", "light_bulb", "wrapped_gift"],
        ["hammer_and_wrench", "gear", "magic_wand"],
        ["beetle", "honeybee", "bug"],
    ])

    private init(lists: [[String]]) {
        ones = lists.map { $0[0] }
        self.lists = lists
        turns = lists.map { _ in true }
    }

    /// Saved per kind as `1|one|list` or `n|one|list`, the list joined with `+`. Saved before there was a choice
    /// it is only the list: several pictures took turns, one was the one. A kind whose pictures are all unknown
    /// gets the standard ones.
    init?(rawValue: String) {
        let parts = rawValue.split(separator: ",", omittingEmptySubsequences: false)
        guard parts.count == TaskKind.all.count else { return nil }
        let known = Set(TilePictures.all)
        func pictures(_ text: Substring) -> [String] { text.split(separator: "+").map(String.init).filter(known.contains) }
        self = .standard
        for (index, part) in parts.enumerated() {
            let fields = part.split(separator: "|", omittingEmptySubsequences: false)
            if fields.count == 3 {
                let list = pictures(fields[2]), one = pictures(fields[1]).first ?? list.first
                guard let one, !list.isEmpty || fields[0] == "1" else { continue }
                ones[index] = one
                lists[index] = list.isEmpty ? [one] : list
                turns[index] = fields[0] == "n"
            } else {
                let list = pictures(part)
                guard let first = list.first else { continue }
                ones[index] = first
                lists[index] = list
                turns[index] = list.count > 1
            }
        }
    }

    var rawValue: String {
        TaskKind.all.indices.map { "\(turns[$0] ? "n" : "1")|\(ones[$0])|\(lists[$0].joined(separator: "+"))" }.joined(separator: ",")
    }

    /// The pictures a kind's items show: the one, or the ones they take turns with, in order.
    subscript(kind: TaskKind) -> [String] {
        let index = Self.index(kind)
        return turns[index] ? lists[index] : [ones[index]]
    }

    func takesTurns(_ kind: TaskKind) -> Bool { turns[Self.index(kind)] }

    mutating func setTakesTurns(_ takesTurns: Bool, for kind: TaskKind) { turns[Self.index(kind)] = takesTurns }

    /// A click on a picture: with One Picture it becomes the one; taking turns it joins them at the end, or
    /// leaves. Taking away the last one goes back to One Picture, with that one.
    mutating func choose(_ name: String, for kind: TaskKind) {
        let index = Self.index(kind)
        guard turns[index] else {
            ones[index] = name
            return
        }
        if let place = lists[index].firstIndex(of: name) {
            if lists[index].count > 1 {
                lists[index].remove(at: place)
            } else {
                turns[index] = false
                ones[index] = name
            }
        } else {
            lists[index].append(name)
        }
    }

    private static func index(_ kind: TaskKind) -> Int { TaskKind.all.firstIndex(of: kind) ?? 0 }
}

/// Which turn each item has among the items of its kind, in the order they were made, so pictures that take
/// turns go round evenly. Archived items count too: archiving one doesn't move the pictures of the ones after
/// it. Deleting one, or changing an item's type, does.
struct TileTurns {
    private var turns: [String: Int] = [:]

    init(_ tasks: [TaskItem]) {
        for (_, items) in Dictionary(grouping: tasks, by: \.kind) {
            for (turn, task) in items.sorted(by: { $0.number < $1.number }).enumerated() { turns[task.id] = turn }
        }
    }

    func turn(of task: TaskItem) -> Int { turns[task.id] ?? Int(task.number) }
}

extension AppModel {
    /// The turns of a project's tiles, archived items included. Archiving, restoring, adding, or changing an
    /// item's type changes the items on the page, so only then are the archived ones read again.
    func tileTurns(for project: Project) -> TileTurns {
        // Deleting an archived item, or an import, leaves the items on the page as they were: this redraws it.
        _ = storeRevision
        let live = tasks.filter { $0.projectId == project.id }
        var hasher = Hasher()
        hasher.combine(project.id)
        for task in live {
            hasher.combine(task.id)
            hasher.combine(task.kind)
        }
        let key = hasher.finalize()
        if let cache = tileTurnsCache, cache.key == key { return cache.turns }
        let archived: [TaskItem]
        do {
            archived = try store.archivedTasks(projectId: project.id)
        } catch {
            // Shown like any store call's failure (`attempt`), once the page has been drawn, and not kept, so the
            // next drawing reads the archive again.
            let message = error.userMessage
            DispatchQueue.main.async { self.errorMessage = message }
            return TileTurns(live)
        }
        let turns = TileTurns(live + archived)
        tileTurnsCache = (key, turns)
        return turns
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
        return switch name {
        case "memo": String(localized: "Memo")
        case "clipboard": String(localized: "Clipboard")
        case "pushpin": String(localized: "Pushpin")
        case "paperclip": String(localized: "Paperclip")
        case "open_book": String(localized: "Open book")
        case "books": String(localized: "Books")
        case "package": String(localized: "Package")
        case "bookmark": String(localized: "Bookmark")
        case "artist_palette": String(localized: "Artist palette")
        case "alarm_clock": String(localized: "Alarm clock")
        case "rocket": String(localized: "Rocket")
        case "light_bulb": String(localized: "Light bulb")
        case "wrapped_gift": String(localized: "Wrapped gift")
        case "glowing_star": String(localized: "Glowing star")
        case "sparkles": String(localized: "Sparkles")
        case "gem_stone": String(localized: "Gem stone")
        case "fire": String(localized: "Fire")
        case "seedling": String(localized: "Seedling")
        case "puzzle_piece": String(localized: "Puzzle piece")
        case "robot": String(localized: "Robot")
        case "hammer_and_wrench": String(localized: "Hammer and wrench")
        case "gear": String(localized: "Gear")
        case "magic_wand": String(localized: "Magic wand")
        case "wrench": String(localized: "Wrench")
        case "chart_increasing": String(localized: "Chart increasing")
        case "high_voltage": String(localized: "High voltage")
        case "beetle": String(localized: "Beetle")
        case "honeybee": String(localized: "Honeybee")
        case "bug": String(localized: "Bug")
        case "lady_beetle": String(localized: "Lady beetle")
        default: words.prefix(1).uppercased() + words.dropFirst()
        }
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

    /// Draws the tile of `task` in `rect`. The item's number turns its shape, so neighbors differ but a tile never
    /// changes; its `turn` among its kind picks its picture.
    static func draw(_ task: TaskItem, turn: Int, tone: TileTones.Tone, look: TileLook, in rect: CGRect, context: GraphicsContext, dimmed: Bool = false) {
        var context = context
        if dimmed { context.opacity = 0.2 }
        let side = rect.width
        let isLate = task.status != .done && (task.dueDate.map(Day.isOverdue) ?? false)
        draw(task.kind, task.status, number: Int(task.number), turn: turn, tone: tone, look: look, in: rect, context: context)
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
    static func draw(_ kind: TaskKind, _ status: TaskStatus, number: Int, turn: Int, tone: TileTones.Tone, look: TileLook, in rect: CGRect,
                     context: GraphicsContext, marksDone: Bool = true) {
        let frame = Path(roundedRect: rect, cornerRadius: min(12, rect.width * 0.16), style: .continuous)
        if let picture = look.picture(kind, turn: turn) {
            drawPicture(picture, status, tone: tone, frame: frame, in: rect, context: context, marksDone: marksDone)
        } else {
            drawShape(kind, status, number: number, tone: tone, frame: frame, in: rect, context: context)
        }
    }

    private static func drawPicture(_ picture: TilePictures.Picture, _ status: TaskStatus, tone: TileTones.Tone, frame: Path, in rect: CGRect,
                                    context: GraphicsContext, marksDone: Bool) {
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
        if status == .done, marksDone, side >= 30 {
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
    /// The ✓ of a finished item; off where the tile only shows the look.
    var marksDone = true

    var body: some View {
        Canvas { context, size in
            TileArt.draw(kind, status, number: 0, turn: 0, tone: tone, look: look, in: CGRect(origin: .zero, size: size), context: context,
                         marksDone: marksDone)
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
