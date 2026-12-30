import AppKit
import OpenBoardCore
import SwiftUI

/// A project's window theme: a gradient of up to three colors, a light, dark, or system look for the
/// sidebar, how strongly it tints, and grain. Two themes blend by any fraction, so a swipe carries the
/// window from one project's colors to the next.
struct SpaceTheme: Equatable {
    /// Always three stops, so themes with different color counts blend stop by stop.
    var stops: [Color]
    var mode: ThemeMode
    /// The opaque light or dark layer under the gradient when the mode isn't Auto.
    var base: Color
    var baseOpacity: Double
    /// 0 to 1.
    var intensity: Double
    /// 0 to 1.
    var grain: Double

    static let none = SpaceTheme(colors: [.gray], mode: .auto, intensity: 0, grain: 0)

    init(colors: [Color], mode: ThemeMode, intensity: Double, grain: Double) {
        let colors = colors.isEmpty ? [Color.gray] : colors
        switch colors.count {
        case 1: stops = [colors[0], colors[0], colors[0]]
        case 2: stops = [colors[0], colors[0].mix(with: colors[1], by: 0.5), colors[1]]
        default: stops = Array(colors.prefix(3))
        }
        self.mode = mode
        switch mode {
        case .light: (base, baseOpacity) = (Color(white: 0.965), 1)
        case .dark: (base, baseOpacity) = (Color(white: 0.13), 1)
        case .auto: (base, baseOpacity) = (Color(white: 0.5), 0)
        }
        self.intensity = intensity
        self.grain = grain
    }

    init(_ project: Project?) {
        guard let project else {
            self = .none
            return
        }
        self.init(
            colors: Self.colors(of: project),
            mode: project.themeMode,
            intensity: Double(project.themeIntensity.clamped(to: 0...100)) / 100,
            grain: Double(project.themeGrain.clamped(to: 0...100)) / 100
        )
    }

    /// The theme colors, or the project color when none are set.
    static func colors(of project: Project) -> [Color] {
        let colors = project.themeColors.compactMap(HSB.init(hex:)).map(\.color)
        return colors.isEmpty ? [Palette.color(project.color)] : colors
    }

    /// The color scheme the sidebar uses for this theme; `nil` follows the system.
    var colorScheme: ColorScheme? {
        switch mode {
        case .light: .light
        case .dark: .dark
        case .auto: nil
        }
    }

    /// This theme moved `fraction` of the way toward `other`.
    func mixed(with other: SpaceTheme, by fraction: Double) -> SpaceTheme {
        let t = fraction.clamped(to: 0...1)
        if t == 0 { return self }
        if t == 1 { return other }
        var mixed = self
        mixed.stops = zip(stops, other.stops).map { $0.mix(with: $1, by: t) }
        mixed.mode = t < 0.5 ? mode : other.mode
        mixed.base = base.mix(with: other.base, by: t)
        mixed.baseOpacity = baseOpacity + (other.baseOpacity - baseOpacity) * t
        mixed.intensity = intensity + (other.intensity - intensity) * t
        mixed.grain = grain + (other.grain - grain) * t
        return mixed
    }
}

/// A color as hue, saturation, and brightness, each 0 to 1, stored as `#RRGGBB`.
struct HSB: Equatable {
    var hue: Double
    var saturation: Double
    var brightness: Double

    init(hue: Double, saturation: Double, brightness: Double) {
        self.hue = hue
        self.saturation = saturation
        self.brightness = brightness
    }

    init?(hex: String) {
        let digits = hex.hasPrefix("#") ? String(hex.dropFirst()) : hex
        guard digits.count == 6, let value = UInt32(digits, radix: 16) else { return nil }
        let color = NSColor(
            srgbRed: CGFloat((value >> 16) & 0xFF) / 255,
            green: CGFloat((value >> 8) & 0xFF) / 255,
            blue: CGFloat(value & 0xFF) / 255,
            alpha: 1
        )
        self.init(color)
    }

    init(_ color: Color) {
        self.init(NSColor(color))
    }

    private init(_ color: NSColor) {
        var hue: CGFloat = 0, saturation: CGFloat = 0, brightness: CGFloat = 0, alpha: CGFloat = 0
        (color.usingColorSpace(.sRGB) ?? color).getHue(&hue, saturation: &saturation, brightness: &brightness, alpha: &alpha)
        self.init(hue: hue, saturation: saturation, brightness: brightness)
    }

    var color: Color {
        Color(hue: hue, saturation: saturation, brightness: brightness)
    }

    var hex: String {
        let color = NSColor(colorSpace: .sRGB, hue: hue, saturation: saturation, brightness: brightness, alpha: 1)
        func byte(_ component: CGFloat) -> Int { Int((component.clamped(to: 0...1) * 255).rounded()) }
        return String(format: "#%02X%02X%02X", byte(color.redComponent), byte(color.greenComponent), byte(color.blueComponent))
    }
}

/// Where the project theme tints the window.
enum ThemeTint: String, CaseIterable, Identifiable {
    case window, sidebar, off

    var id: Self { self }

    var title: String {
        switch self {
        case .window: String(localized: "Sidebar and window")
        case .sidebar: String(localized: "Sidebar only")
        case .off: String(localized: "Off")
        }
    }
}

/// The theme gradient and grain. `progress` blends `theme` toward `other` and animates, so a click on a
/// project icon fades the colors over the same curve that slides the sidebar page.
struct ThemeBackground: View, Animatable {
    var theme: SpaceTheme
    var other: SpaceTheme?
    var progress: Double
    /// The lighter wash behind the content area instead of the full sidebar color.
    var isWash = false
    @Environment(\.colorScheme) private var colorScheme

    var animatableData: Double {
        get { progress }
        set { progress = newValue }
    }

    var body: some View {
        let shown = other.map { theme.mixed(with: $0, by: progress) } ?? theme
        let isDark = (isWash ? colorScheme : shown.colorScheme ?? colorScheme) == .dark
        // Intensity is how solid the sidebar is: at 0 the desktop shows through the sidebar material
        // with only a light tint; at 100 it is an opaque base with the full gradient over it.
        let strength = isWash
            ? shown.intensity * (isDark ? 0.55 : 0.7) * 0.22
            : (0.25 + 0.55 * shown.intensity) * (isDark ? 0.8 : 1)
        ZStack {
            if !isWash {
                let base = shown.baseOpacity > 0 ? shown.base : Color(white: isDark ? 0.13 : 0.965)
                base.opacity(0.92 * shown.intensity)
            }
            LinearGradient(colors: shown.stops, startPoint: .topLeading, endPoint: .bottomTrailing)
                .opacity(strength)
            if shown.grain > 0 && strength > 0 {
                Grain.image
                    .resizable(resizingMode: .tile)
                    .blendMode(isDark ? .plusLighter : .multiply)
                    .opacity(shown.grain * (isDark ? 0.08 : 0.14) * (isWash ? 0.5 : 1))
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// A small tile of fixed noise. Seeded, so snapshots stay the same between runs.
enum Grain {
    static let image: Image = {
        let side = 128
        var state: UInt64 = 0x9E37_79B9_7F4A_7C15
        var pixels = [UInt8](repeating: 0, count: side * side)
        for index in pixels.indices {
            state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            pixels[index] = UInt8(truncatingIfNeeded: state >> 56)
        }
        guard let provider = CGDataProvider(data: Data(pixels) as CFData),
              let cgImage = CGImage(
                  width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 8, bytesPerRow: side,
                  space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue),
                  provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent
              )
        else { return Image(systemName: "circle") }
        return Image(decorative: cgImage, scale: 2)
    }()
}

extension Comparable {
    func clamped(to range: ClosedRange<Self>) -> Self {
        min(max(self, range.lowerBound), range.upperBound)
    }
}
