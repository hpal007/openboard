import AppKit
import SwiftUI

/// SwiftUI mirrors layout, `offset`, `position`, shapes, and gradients for right-to-left languages, but
/// pointer locations, measured frames, `Canvas`, and scroll events stay physical: x grows to the right.
/// Code that mixes the two turns one into the other with these.
extension NSUserInterfaceLayoutDirection {
    /// 1 where forward is to the right, -1 where it's to the left.
    @MainActor static var forward: CGFloat { NSApp.userInterfaceLayoutDirection == .rightToLeft ? -1 : 1 }
}

extension LayoutDirection {
    /// A pointer's distance from the leading edge of a view `width` wide.
    func fromLeading(_ x: CGFloat, width: CGFloat) -> CGFloat {
        self == .rightToLeft ? width - x : x
    }
}

/// Lays `content` out from the left in every language, for views placed at measured or pointed-at
/// coordinates. What's inside reads the language's own direction again.
struct PhysicalCoordinates<Content: View>: View {
    @Environment(\.layoutDirection) private var direction
    @ViewBuilder let content: (LayoutDirection) -> Content

    var body: some View {
        content(direction).environment(\.layoutDirection, .leftToRight)
    }
}
