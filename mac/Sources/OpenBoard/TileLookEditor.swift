import OpenBoardCore
import SwiftUI

/// The look of the tiles as saved, for the views that draw or change it.
struct StoredTileLook: DynamicProperty {
    @AppStorage(SettingKey.tileArt) var art: TileArtStyle = .pictures
    @AppStorage(SettingKey.tilePictures) var pictures: TilePictureChoice = .standard
    @AppStorage(SettingKey.tileColoring) var coloring: TileColoring = .type
    @AppStorage(SettingKey.tileColors) var colors: TileColors = .standard
    /// Empty for the project's own color.
    @AppStorage(SettingKey.tileColor) var single = ""

    var look: TileLook {
        TileLook(art: TilePictures.isAvailable ? art : .shapes, coloring: coloring, pictures: pictures, colors: colors, single: HSB(hex: single))
    }

    func reset() {
        art = .pictures
        pictures = .standard
        coloring = .type
        colors = .standard
        single = ""
    }
}

/// Changes what is on the tiles and their colors, with the result in view all the time.
struct TileLookEditor: View {
    let project: Project
    let modules: [Module]
    private let stored = StoredTileLook()
    @Environment(\.self) private var environment
    @ViewState private var kind: TaskKind = .bug

    /// What is under each choice has a fixed height: a popover that grows or shrinks jumps to another place.
    private static let artHeight: CGFloat = 176
    private static let colorHeight: CGFloat = 190

    var body: some View {
        let look = stored.look
        let tones = TileTones(project: project, modules: modules, look: look, in: environment)
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                ForEach(TaskKind.all, id: \.self) { typeButton($0, look: look, tones: tones) }
            }
            if TilePictures.isAvailable {
                choice(String(localized: "On the tiles"), stored.$art, TileArtStyle.allCases) { $0.title }
                Group {
                    if look.art == .pictures { pictureGrid } else { hint(String(localized: "Each type has its own shape, turned a little differently from one item to the next.")) }
                }
                .frame(height: Self.artHeight, alignment: .top)
            }
            choice(String(localized: "Color by"), stored.$coloring, TileColoring.allCases) { $0.title }
            Group {
                switch look.coloring {
                case .type:
                    VStack(alignment: .leading, spacing: 10) {
                        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 3), spacing: 6) {
                            ForEach(TileColors.sets, id: \.name) { set in colorSet(set.name, set.colors) }
                        }
                        ColorBars(title: String(localized: "Color of \(kind.title.insideSentence)s"), color: Binding(get: { stored.colors[kind] }, set: { stored.colors[kind] = $0 }))
                    }
                case .single:
                    VStack(alignment: .leading, spacing: 12) {
                        ColorBars(title: String(localized: "Color of every tile"), color: Binding(
                            get: { HSB(hex: stored.single) ?? HSB(Palette.color(project.color)) },
                            set: { stored.single = $0.hex }
                        ))
                        Button("Use Each Project's Own Color") { stored.single = "" }.controlSize(.small).disabled(stored.single.isEmpty)
                    }
                case .module:
                    hint(modules.isEmpty ? String(localized: "This project has no modules, so its tiles keep the colors of their type.")
                         : String(localized: "Every module has a shade near the project's color."))
                }
            }
            .frame(height: Self.colorHeight, alignment: .top)
            Divider()
            Button("Reset") { stored.reset() }
                .controlSize(.small)
                .disabled(look == TileLook(art: TilePictures.isAvailable ? .pictures : .shapes))
        }
        .padding(18)
        .frame(width: 364)
        .fixedSize()
    }

    private func typeButton(_ item: TaskKind, look: TileLook, tones: TileTones) -> some View {
        Button {
            kind = item
        } label: {
            VStack(spacing: 6) {
                TileSwatch(kind: item, status: .done, tone: tones.sample(item), look: look, side: 66, marksDone: false)
                    .padding(3)
                    .overlay {
                        if kind == item { RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(.primary, lineWidth: 1.8) }
                    }
                Text(item.title).font(.system(size: 11.5)).lineLimit(1).fixedSize().frame(width: 74)
                    .foregroundStyle(kind == item ? .primary : .secondary)
            }
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .help("Change how \(item.title.insideSentence)s look")
        .accessibilityLabel("Change how \(item.title.insideSentence)s look")
        .accessibilityAddTraits(kind == item ? .isSelected : [])
    }

    /// Whether the chosen type shows one picture or takes turns, then every picture to click. Taking turns, the
    /// chosen ones carry their place in the order.
    private var pictureGrid: some View {
        let chosen = stored.pictures[kind], takesTurns = stored.pictures.takesTurns(kind)
        let name = kind.title.insideSentence
        return VStack(alignment: .leading, spacing: 10) {
            choice(String(localized: "\(kind.title)s show"), Binding(get: { takesTurns ? PictureCount.turns : .one },
                                                 set: { stored.pictures.setTakesTurns($0 == .turns, for: kind) }),
                   PictureCount.allCases) { $0.title }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 0), count: 10), spacing: 2) {
                ForEach(TilePictures.all, id: \.self) { picture in
                    let place = chosen.firstIndex(of: picture)
                    Button {
                        stored.pictures.choose(picture, for: kind)
                    } label: {
                        (TilePictures.picture(picture)?.color ?? Image(systemName: "questionmark"))
                            .resizable().scaledToFit()
                            .frame(width: 23, height: 23)
                            .padding(4)
                            .background {
                                if place != nil {
                                    RoundedRectangle(cornerRadius: 8, style: .continuous).fill(.tint.opacity(0.28))
                                        .strokeBorder(.tint, lineWidth: 1.5)
                                }
                            }
                            .overlay(alignment: .topTrailing) {
                                if takesTurns, let place {
                                    Text("\(place + 1)")
                                        .font(.system(size: 9, weight: .bold).monospacedDigit())
                                        .foregroundStyle(.white)
                                        .frame(width: 14, height: 14)
                                        .background(Circle().fill(.tint))
                                        .offset(x: 2, y: -3)
                                }
                            }
                            .contentShape(Rectangle())
                    }
                    // Over the next picture's background, so its number shows.
                    .zIndex(place == nil ? 0 : 1)
                    .buttonStyle(.plain)
                    .focusEffectDisabled()
                    .help(TilePictures.title(picture))
                    .accessibilityLabel("\(TilePictures.title(picture)) picture")
                    .accessibilityValue(takesTurns ? place.map { String(localized: "number \($0 + 1)") } ?? "" : "")
                    .accessibilityAddTraits(place != nil ? .isSelected : [])
                }
            }
            hint(takesTurns
                 ? String(localized: "Click to add or take away. \(kind.title)s take turns in the order they were made: 1, 2, and so on, then 1 again.")
                 : String(localized: "Click a picture, and every \(name) shows it."))
        }
    }

    private func hint(_ text: String) -> some View {
        Text(text).font(.system(size: 12)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
    }

    private func choice<Value: Hashable & Identifiable>(_ title: String, _ value: Binding<Value>, _ options: [Value], name: @escaping (Value) -> String) -> some View {
        HStack {
            Text(title).font(.system(size: 13)).lineLimit(1).fixedSize()
            Spacer(minLength: 12)
            GlassTabs(selection: value, options: options.map { ($0, name($0)) })
                .frame(width: CGFloat(options.count) * 84)
                .accessibilityLabel(title)
        }
    }

    private func colorSet(_ name: String, _ colors: TileColors) -> some View {
        let isSelected = stored.colors == colors
        return Button {
            stored.colors = colors
        } label: {
            VStack(spacing: 5) {
                HStack(spacing: 0) {
                    ForEach(TaskKind.all, id: \.self) { Rectangle().fill(colors[$0].color) }
                }
                .frame(height: 18)
                .clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
                Text(name).font(.system(size: 11)).foregroundStyle(isSelected ? .primary : .secondary)
            }
            .padding(6)
            .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(.quaternary.opacity(isSelected ? 0.9 : 0)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .accessibilityLabel("\(name) colors")
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
}

/// Any color with two bars: the hue, then its shade from pale to deep.
private struct ColorBars: View {
    @Environment(\.layoutDirection) private var direction
    let title: String
    @Binding var color: HSB

    /// Pale at 0, full in the middle, deep at 1.
    static func shade(_ hue: Double, _ position: Double) -> HSB {
        position < 0.5
            ? HSB(hue: hue, saturation: 0.25 + position * 1.2, brightness: 0.96)
            : HSB(hue: hue, saturation: 0.85, brightness: 0.96 - (position - 0.5) * 1.1)
    }

    static func position(_ color: HSB) -> Double {
        color.saturation < 0.8 && color.brightness > 0.6
            ? ((color.saturation - 0.25) / 1.2).clamped(to: 0...0.5)
            : (0.5 + (0.96 - color.brightness) / 1.1).clamped(to: 0.5...1)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            Text(title).font(.system(size: 12)).foregroundStyle(.secondary)
            bar(String(localized: "Hue"), value: color.hue, knob: HSB(hue: color.hue, saturation: 0.85, brightness: 0.96).color,
                colors: stride(from: 0, through: 1, by: 0.125).map { HSB(hue: $0, saturation: 0.8, brightness: 0.95).color }) {
                color = HSB(hue: min($0, 0.999), saturation: color.saturation, brightness: color.brightness)
            }
            bar(String(localized: "Shade"), value: Self.position(color), knob: color.color,
                colors: stride(from: 0, through: 1, by: 0.25).map { Self.shade(color.hue, $0).color }) { color = Self.shade(color.hue, $0) }
        }
    }

    private func bar(_ name: String, value: Double, knob: Color, colors: [Color], change: @escaping (Double) -> Void) -> some View {
        GeometryReader { geometry in
            let size: CGFloat = 20, room = max(1, geometry.size.width - size)
            ZStack(alignment: .leading) {
                Capsule().fill(LinearGradient(colors: colors, startPoint: .leading, endPoint: .trailing)).frame(height: 12)
                Circle().fill(knob).overlay(Circle().strokeBorder(.white, lineWidth: 2.5)).shadow(color: .black.opacity(0.35), radius: 2, y: 1)
                    .frame(width: size, height: size)
                    .offset(x: room * value.clamped(to: 0...1))
            }
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { change(((direction.fromLeading($0.location.x, width: geometry.size.width) - size / 2) / room).clamped(to: 0...1)) })
        }
        .frame(height: 22)
        .accessibilityElement()
        .accessibilityLabel(name)
        .accessibilityValue("\(Int((value * 100).rounded())) percent")
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: change((value + 0.05).clamped(to: 0...1))
            case .decrement: change((value - 0.05).clamped(to: 0...1))
            @unknown default: break
            }
        }
    }
}

/// Whether a type's tiles all show one picture or take turns with several.
private enum PictureCount: CaseIterable, Identifiable {
    case one, turns
    var id: Self { self }
    var title: String { self == .one ? String(localized: "One Picture") : String(localized: "Take Turns") }
}
