import OpenBoardCore
import SwiftUI

/// Arc-style theme editor in a popover beside the sidebar. Nothing dims: every change shows on the
/// sidebar and window at once, and closing the popover saves.
///
/// - Top: Auto, Light, or Dark sidebar.
/// - Field: drag up to three color handles. The angle around the center picks the hue, the distance
///   from it the saturation. The big handle turns the whole set, so the colors stay in harmony; the
///   small ones move alone. Plus adds a matching color, minus removes the selected one.
/// - Swatches: vivid, pastel, and neutral pages. A swatch recolors every handle and keeps their spacing.
///   The empty ring turns the tint off.
/// - Wave slider: how solid the sidebar is, from see-through to opaque (the wave grows with it). Dial: grain.
/// - The editor itself turns light or dark with the chosen mode.
struct ThemeEditor: View {
    let model: AppModel
    @ViewState private var draft: Project
    @ViewState private var handles: [HSB]
    @ViewState private var selected = 0
    @ViewState private var swatchPage = 0
    @Environment(\.colorScheme) private var systemScheme

    /// Light or Dark turns the editor too; Auto follows the system.
    private var editorScheme: ColorScheme? {
        SpaceTheme(draft).colorScheme
    }

    init(model: AppModel, project: Project) {
        self.model = model
        _draft = State(initialValue: project)
        _handles = State(initialValue: SpaceTheme.colors(of: project).map(HSB.init))
    }

    var body: some View {
        VStack(spacing: 14) {
            VStack(spacing: 0) {
                ModePicker(mode: $draft.themeMode)
                    .padding(.top, 12)
                ColorField(handles: $handles, selected: $selected)
                AddRemoveButtons(count: handles.count, add: addHandle, remove: removeHandle)
                    .padding(.bottom, 10)
            }
            .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(.quaternary.opacity(0.5)))

            SwatchRow(
                page: $swatchPage,
                current: draft.themeIntensity == 0 ? nil : handles.first,
                isNoColor: draft.themeIntensity == 0,
                pick: recolor,
                noColor: { draft.themeIntensity = 0 }
            )

            HStack(spacing: 18) {
                WaveSlider(value: percent(\.themeIntensity))
                    .help("Sidebar transparency: left lets the desktop show through, right is solid")
                GrainDial(value: percent(\.themeGrain))
                    .help("Grain")
            }
        }
        .padding(14)
        .frame(width: 340)
        .environment(\.colorScheme, editorScheme ?? systemScheme)
        .background(WindowAppearance(scheme: editorScheme))
        .onChange(of: handles) { publish() }
        .onChange(of: draft) { model.previewTheme(draft) }
        .onDisappear { model.saveTheme(of: draft.id) }
    }

    private func percent(_ keyPath: WritableKeyPath<Project, Int64>) -> Binding<Double> {
        Binding(
            get: { Double(draft[keyPath: keyPath]) / 100 },
            set: { draft[keyPath: keyPath] = Int64(($0 * 100).rounded()) }
        )
    }

    private func publish() {
        let hexes = handles.map(\.hex)
        if draft.themeColors != hexes { draft.themeColors = hexes }
    }

    /// Moves the first handle to `swatch` and turns the others with it, keeping their spacing. A
    /// neutral swatch makes every handle that gray.
    private func recolor(_ swatch: HSB) {
        guard let first = handles.first else { return }
        if draft.themeIntensity == 0 { draft.themeIntensity = 50 }
        handles = handles.map { handle in
            if swatch.saturation < 0.05 {
                return HSB(hue: handle.hue, saturation: 0, brightness: swatch.brightness)
            }
            let hue = (swatch.hue + handle.hue - first.hue + 1).truncatingRemainder(dividingBy: 1)
            let saturation = (swatch.saturation + handle.saturation - first.saturation).clamped(to: 0.15...1)
            return HSB(hue: hue, saturation: saturation, brightness: swatch.brightness)
        }
        handles[0] = swatch
    }

    private func addHandle() {
        guard handles.count < 3, let last = handles.last else { return }
        let hue = (last.hue + 0.18).truncatingRemainder(dividingBy: 1)
        handles.append(HSB(hue: hue, saturation: max(0.35, last.saturation), brightness: last.brightness))
        selected = handles.count - 1
    }

    private func removeHandle() {
        guard handles.count > 1 else { return }
        handles.remove(at: handles.indices.contains(selected) ? selected : handles.count - 1)
        selected = min(selected, handles.count - 1)
    }
}

private struct ModePicker: View {
    @Binding var mode: ThemeMode

    private let modes: [(ThemeMode, String, String)] = [
        (.auto, "sparkles", String(localized: "Follow the system")),
        (.light, "sun.max", String(localized: "Light sidebar")),
        (.dark, "moon.stars", String(localized: "Dark sidebar")),
    ]

    var body: some View {
        HStack(spacing: 14) {
            ForEach(modes, id: \.0) { choice, symbol, help in
                Button {
                    mode = choice
                } label: {
                    Image(systemName: symbol)
                        .font(.system(size: 15))
                        .foregroundStyle(mode == choice ? .primary : .secondary)
                        .frame(width: 34, height: 34)
                        .overlay {
                            if mode == choice {
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .strokeBorder(.tint, lineWidth: 2)
                            }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .help(help)
                .accessibilityLabel(help)
                .accessibilityAddTraits(mode == choice ? .isSelected : [])
            }
        }
    }
}

/// The dotted color field with draggable handles. Each dot shows the color under it, faintly.
private struct ColorField: View {
    @Binding var handles: [HSB]
    @Binding var selected: Int
    @ViewState private var dragging: Int?

    private let height: CGFloat = 230

    var body: some View {
        GeometryReader { geometry in
            let center = CGPoint(x: geometry.size.width / 2, y: geometry.size.height / 2)
            let radius = min(geometry.size.width, geometry.size.height) / 2 - 18
            ZStack {
                Canvas { context, size in
                    let step: CGFloat = 11
                    var y = step / 2
                    while y < size.height {
                        var x = step / 2
                        while x < size.width {
                            let color = Self.color(at: CGPoint(x: x, y: y), center: center, radius: radius, brightness: 0.9)
                            context.fill(
                                Path(ellipseIn: CGRect(x: x - 1, y: y - 1, width: 2, height: 2)),
                                with: .color(color.opacity(0.55))
                            )
                            x += step
                        }
                        y += step
                    }
                }
                ForEach(Array(handles.enumerated()), id: \.offset) { index, handle in
                    let size: CGFloat = index == 0 ? 42 : 30
                    Circle()
                        .fill(handle.color)
                        .overlay(Circle().strokeBorder(.white, lineWidth: index == selected ? 5 : 3))
                        .shadow(color: .black.opacity(0.3), radius: index == selected ? 5 : 2, y: 1)
                        .frame(width: size, height: size)
                        .position(Self.point(of: handle, center: center, radius: radius))
                        .accessibilityLabel("Color \(index + 1)")
                }
            }
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        if dragging == nil {
                            dragging = nearestHandle(to: value.startLocation, center: center, radius: radius) ?? selected
                            selected = dragging ?? selected
                        }
                        guard let index = dragging, handles.indices.contains(index) else { return }
                        let (hue, saturation) = Self.hueAndSaturation(at: value.location, center: center, radius: radius)
                        if index == 0 {
                            // The big handle turns the whole set: every color moves by the same hue and saturation.
                            let old = handles[0]
                            let turn = hue - old.hue
                            let reach = saturation - old.saturation
                            handles = handles.enumerated().map { other, handle in
                                if other == 0 { return HSB(hue: hue, saturation: saturation, brightness: handle.brightness) }
                                return HSB(
                                    hue: (handle.hue + turn + 1).truncatingRemainder(dividingBy: 1),
                                    saturation: (handle.saturation + reach).clamped(to: 0...1),
                                    brightness: handle.brightness
                                )
                            }
                        } else {
                            var handle = handles[index]
                            handle.hue = hue
                            handle.saturation = saturation
                            handles[index] = handle
                        }
                    }
                    .onEnded { _ in dragging = nil }
            )
        }
        // A hue has one place on the field in every language.
        .environment(\.layoutDirection, .leftToRight)
        .frame(height: height)
    }

    private func nearestHandle(to point: CGPoint, center: CGPoint, radius: CGFloat) -> Int? {
        let distances = handles.enumerated().map { index, handle in
            let spot = Self.point(of: handle, center: center, radius: radius)
            return (index, hypot(spot.x - point.x, spot.y - point.y))
        }
        return distances.filter { $0.1 < 28 }.min { $0.1 < $1.1 }?.0
    }

    static func hueAndSaturation(at point: CGPoint, center: CGPoint, radius: CGFloat) -> (Double, Double) {
        let dx = point.x - center.x
        let dy = center.y - point.y
        var hue = atan2(dy, dx) / (2 * .pi)
        if hue < 0 { hue += 1 }
        return (Double(hue), Double(min(1, hypot(dx, dy) / radius)))
    }

    static func point(of handle: HSB, center: CGPoint, radius: CGFloat) -> CGPoint {
        let angle = handle.hue * 2 * .pi
        let distance = handle.saturation * radius
        return CGPoint(x: center.x + cos(angle) * distance, y: center.y - sin(angle) * distance)
    }

    static func color(at point: CGPoint, center: CGPoint, radius: CGFloat, brightness: Double) -> Color {
        let (hue, saturation) = hueAndSaturation(at: point, center: center, radius: radius)
        return Color(hue: hue, saturation: saturation, brightness: brightness)
    }
}

private struct AddRemoveButtons: View {
    let count: Int
    let add: () -> Void
    let remove: () -> Void

    var body: some View {
        HStack(spacing: 36) {
            Button(action: remove) {
                Image(systemName: "minus").frame(width: 24, height: 24).contentShape(Rectangle())
            }
            .disabled(count <= 1)
            .help("Remove the selected color")
            Button(action: add) {
                Image(systemName: "plus").frame(width: 24, height: 24).contentShape(Rectangle())
            }
            .disabled(count >= 3)
            .help("Add a color (up to three)")
        }
        .buttonStyle(.borderless)
        .font(.system(size: 14, weight: .medium))
        .foregroundStyle(.secondary)
    }
}

/// Preset colors, nine at a time: vivid, pastel, and neutral. The neutral page starts with an empty
/// ring, which turns the tint off.
private struct SwatchRow: View {
    @Binding var page: Int
    let current: HSB?
    let isNoColor: Bool
    let pick: (HSB) -> Void
    let noColor: () -> Void

    static let presets: [[String]] = [
        ["#E5484D", "#F76B15", "#FFC53D", "#46A758", "#12A594", "#0090FF", "#3E63DD", "#8E4EC6", "#D6409F"],
        ["#F4C2C2", "#F8D5B5", "#F6E7A8", "#C8E6C0", "#B8E3DC", "#BBD8F2", "#C9C8F2", "#DCC6EE", "#F1C4DD"],
        ["#FFFFFF", "#E4E4E4", "#C4C4C4", "#9C9C9C", "#747474", "#4E4E4E", "#2C2C2C", "#000000"],
    ]
    static let pageNames = [String(localized: "Vivid"), String(localized: "Pastel"), String(localized: "Neutral")]
    private static let neutralPage = 2

    var body: some View {
        VStack(spacing: 6) {
            HStack(spacing: 6) {
                Button {
                    page = max(0, page - 1)
                } label: {
                    Image(systemName: "chevron.backward").frame(width: 16, height: 28)
                }
                .disabled(page == 0)
                .help("Previous colors")
                if page == Self.neutralPage {
                    Button(action: noColor) {
                        Circle()
                            .strokeBorder(.secondary, style: StrokeStyle(lineWidth: 1.5, dash: [3, 2]))
                            .frame(width: 24, height: 24)
                            .overlay {
                                if isNoColor {
                                    Circle().strokeBorder(.primary.opacity(0.8), lineWidth: 2).padding(-3)
                                }
                            }
                            .contentShape(Circle())
                    }
                    .buttonStyle(.plain)
                    .help("No color")
                    .accessibilityLabel("No color")
                }
                ForEach(Self.presets[page], id: \.self) { hex in
                    let swatch = HSB(hex: hex) ?? HSB(hue: 0, saturation: 0, brightness: 0.5)
                    Button {
                        pick(swatch)
                    } label: {
                        Circle()
                            .fill(swatch.color)
                            .overlay(Circle().strokeBorder(.primary.opacity(0.15), lineWidth: 1))
                            .frame(width: 24, height: 24)
                            .overlay {
                                if current?.hex == swatch.hex {
                                    Circle().strokeBorder(.primary.opacity(0.8), lineWidth: 2).padding(-3)
                                }
                            }
                    }
                    .buttonStyle(.plain)
                    .help(hex)
                }
                Button {
                    page = min(Self.presets.count - 1, page + 1)
                } label: {
                    Image(systemName: "chevron.forward").frame(width: 16, height: 28)
                }
                .disabled(page == Self.presets.count - 1)
                .help("More colors")
            }
            HStack(spacing: 5) {
                ForEach(Self.presets.indices, id: \.self) { index in
                    Circle()
                        .fill(index == page ? AnyShapeStyle(.primary.opacity(0.6)) : AnyShapeStyle(.secondary.opacity(0.3)))
                        .frame(width: 5, height: 5)
                }
            }
            .accessibilityElement()
            .accessibilityLabel("\(Self.pageNames[page]) colors, page \(page + 1) of \(Self.presets.count)")
        }
        .buttonStyle(.borderless)
        .foregroundStyle(.secondary)
    }
}

/// Gives the window this view sits in (here, the popover) a light or dark look; `nil` follows the app.
private struct WindowAppearance: NSViewRepresentable {
    let scheme: ColorScheme?

    func makeNSView(context: Context) -> NSView {
        NSView()
    }

    func updateNSView(_ view: NSView, context: Context) {
        let appearance = scheme.map { NSAppearance(named: $0 == .dark ? .darkAqua : .aqua) } ?? nil
        DispatchQueue.main.async { view.window?.appearance = appearance }
    }
}

/// A slider drawn as a wave: the part before the thumb is bright, the rest faint.
private struct WaveSlider: View {
    @Binding var value: Double
    @Environment(\.layoutDirection) private var direction

    private let thumb = CGSize(width: 22, height: 50)

    var body: some View {
        GeometryReader { geometry in
            let width = geometry.size.width
            let travel = width - thumb.width
            let x = travel * value.clamped(to: 0...1) + thumb.width / 2
            ZStack(alignment: .leading) {
                Capsule().fill(.quaternary.opacity(0.6)).frame(height: 30)
                wave(width: width, height: geometry.size.height, amplitude: 11 * value.clamped(to: 0...1))
                    .stroke(.secondary.opacity(0.35), style: StrokeStyle(lineWidth: 3.5, lineCap: .round))
                wave(width: width, height: geometry.size.height, amplitude: 11 * value.clamped(to: 0...1))
                    .stroke(.primary.opacity(0.65), style: StrokeStyle(lineWidth: 3.5, lineCap: .round))
                    .mask(alignment: .leading) { Rectangle().frame(width: x) }
                Capsule()
                    .fill(.white)
                    .shadow(color: .black.opacity(0.3), radius: 3, y: 1)
                    .frame(width: thumb.width, height: thumb.height)
                    .offset(x: x - thumb.width / 2)
            }
            .frame(height: geometry.size.height)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0).onChanged { drag in
                    let x = direction.fromLeading(drag.location.x, width: width)
                    value = Double(((x - thumb.width / 2) / max(1, travel)).clamped(to: 0...1))
                }
            )
        }
        .frame(height: 56)
        .accessibilityElement()
        .accessibilityLabel("Opacity")
        .accessibilityValue("\(Int(value * 100)) percent")
        .accessibilityAdjustableAction { direction in
            value = (value + (direction == .increment ? 0.1 : -0.1)).clamped(to: 0...1)
        }
    }

    /// Flat at no intensity; the stronger the theme, the taller the wave.
    private func wave(width: CGFloat, height: CGFloat, amplitude: CGFloat) -> Path {
        Path { path in
            let mid = height / 2
            let start: CGFloat = 12
            let end = width - 12
            path.move(to: CGPoint(x: start, y: mid))
            var x = start
            while x <= end {
                path.addLine(to: CGPoint(x: x, y: mid + sin((x - start) / 26 * 2 * .pi) * amplitude))
                x += 1
            }
        }
    }
}

/// A knob ringed with dots. Dots up to the indicator light up.
private struct GrainDial: View {
    @Binding var value: Double

    private let size: CGFloat = 76
    private let dots = 24
    private let sweep = 150.0

    var body: some View {
        let angle = (value.clamped(to: 0...1) * 2 - 1) * sweep
        ZStack {
            ForEach(0..<dots, id: \.self) { index in
                let dotAngle = Double(index) / Double(dots) * 360 - 180
                let lit = dotAngle >= -sweep && dotAngle <= angle
                Circle()
                    .fill(lit ? AnyShapeStyle(.primary.opacity(0.7)) : AnyShapeStyle(.secondary.opacity(0.3)))
                    .frame(width: 4, height: 4)
                    .offset(y: -size / 2 + 3)
                    .rotationEffect(.degrees(dotAngle))
            }
            Circle()
                .strokeBorder(.secondary.opacity(0.5), lineWidth: 1)
                .frame(width: size * 0.56, height: size * 0.56)
            Capsule()
                .fill(.white)
                .shadow(color: .black.opacity(0.3), radius: 2, y: 1)
                .frame(width: 7, height: 16)
                .offset(y: -size / 2 + 8)
                .rotationEffect(.degrees(angle))
        }
        .frame(width: size, height: size)
        .environment(\.layoutDirection, .leftToRight)
        .contentShape(Circle())
        .gesture(
            DragGesture(minimumDistance: 0).onChanged { drag in
                let dx = drag.location.x - size / 2
                let dy = size / 2 - drag.location.y
                let degrees = atan2(dx, dy) * 180 / .pi
                value = ((degrees.clamped(to: -sweep...sweep) / sweep) + 1) / 2
            }
        )
        .accessibilityElement()
        .accessibilityLabel("Grain")
        .accessibilityValue("\(Int(value * 100)) percent")
        .accessibilityAdjustableAction { direction in
            value = (value + (direction == .increment ? 0.1 : -0.1)).clamped(to: 0...1)
        }
    }
}
