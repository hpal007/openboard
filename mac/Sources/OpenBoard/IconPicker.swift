import SwiftUI

/// A project's icon, picked like a space icon in Arc: Emoji or Icon, with a trash button that clears
/// it. Emoji has a search field, a scrolling grid, and a bar of categories that jumps between them;
/// Icon is a grid of filled symbols. Every pick applies at once.
struct IconPicker: View {
    @Binding var icon: String
    @ViewState private var tab = Tab.icon
    @ViewState private var query = ""

    enum Tab { case emoji, icon }

    var body: some View {
        VStack(spacing: 10) {
            HStack(spacing: 8) {
                GlassTabs(selection: $tab, options: [(.emoji, String(localized: "Emoji")), (.icon, String(localized: "Icon"))])
                    .frame(width: 150)
                Button {
                    icon = ""
                } label: {
                    Image(systemName: "trash")
                }
                .glassButton(circle: true)
                .controlSize(.small)
                .help("Remove the icon")
            }
            switch tab {
            case .emoji: emojiTab
            case .icon:
                ScrollView {
                    GlyphGrid(items: ProjectIcons.all, selected: icon, pick: { icon = $0 }) { name in
                        Image(systemName: name).font(.system(size: 15, weight: .medium))
                    }
                }
                .scrollIndicators(.never)
            }
        }
        .padding(12)
        .frame(width: 280, height: 330)
        .onAppear { tab = ProjectIcons.isEmoji(icon) ? .emoji : .icon }
    }

    private var emojiTab: some View {
        VStack(spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Search", text: $query).textFieldStyle(.plain)
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .liquidGlass(in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            ScrollViewReader { proxy in
                ScrollView {
                    let items = query.trimmingCharacters(in: .whitespaces).isEmpty ? EmojiCatalog.all : EmojiCatalog.search(query)
                    GlyphGrid(items: items, selected: icon, pick: { icon = $0 }) { emoji in
                        Text(emoji).font(.system(size: 20))
                    }
                }
                Divider()
                HStack {
                    ForEach(EmojiCatalog.categories) { category in
                        Button {
                            query = ""
                            if let first = category.emoji.first {
                                proxy.scrollTo(first, anchor: .top)
                            }
                        } label: {
                            Image(systemName: category.symbol)
                                .frame(maxWidth: .infinity, minHeight: 22)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(.secondary)
                        .help(category.name)
                    }
                }
            }
        }
    }
}

/// A lazy grid of picks, eight a row, kept cheap for the 1,500 emoji: the cells are plain buttons with
/// no state, tooltips, or hover tracking of their own; one hover tracker on the grid places the single
/// highlight that follows the pointer.
private struct GlyphGrid<Cell: View>: View {
    let items: [String]
    let selected: String
    let pick: (String) -> Void
    @ViewBuilder let cell: (String) -> Cell
    @Environment(\.layoutDirection) private var direction
    @ViewState private var hovered: Int?

    private static var size: CGFloat { 30 }
    private static var spacing: CGFloat { 2 }
    private static var columns: Int { 8 }
    private static var width: CGFloat { CGFloat(columns) * size + CGFloat(columns - 1) * spacing }

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.fixed(Self.size), spacing: Self.spacing), count: Self.columns),
                  spacing: Self.spacing) {
            ForEach(items, id: \.self) { item in
                Button { pick(item) } label: {
                    cell(item)
                        .frame(width: Self.size, height: Self.size)
                        .background {
                            if item == selected {
                                RoundedRectangle(cornerRadius: 7, style: .continuous).fill(.primary.opacity(0.18))
                            }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .id(item)
            }
        }
        .frame(width: Self.width, alignment: .topLeading)
        .background(alignment: .topLeading) {
            if let hovered, items.indices.contains(hovered) {
                let stride = Self.size + Self.spacing
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(.primary.opacity(0.09))
                    .frame(width: Self.size, height: Self.size)
                    .offset(x: CGFloat(hovered % Self.columns) * stride, y: CGFloat(hovered / Self.columns) * stride)
            }
        }
        .onContinuousHover { phase in
            switch phase {
            case .active(let point):
                let stride = Self.size + Self.spacing
                let column = Int(direction.fromLeading(point.x, width: Self.width) / stride), row = Int(point.y / stride)
                let index = row * Self.columns + column
                let next = (0..<Self.columns).contains(column) && items.indices.contains(index) ? index : nil
                if next != hovered { hovered = next }
            case .ended:
                hovered = nil
            }
        }
        .frame(maxWidth: .infinity)
    }
}

/// The emoji, by category, built once from Unicode's emoji blocks, with their names for search.
enum EmojiCatalog {
    struct Category: Identifiable {
        let id: String
        let name: String
        let symbol: String
        let emoji: [String]
    }

    static let categories: [Category] = {
        var seen = Set<String>()
        func emoji(_ ranges: [ClosedRange<UInt32>]) -> [String] {
            ranges.flatMap { $0 }.compactMap { value -> String? in
                guard let scalar = Unicode.Scalar(value), scalar.properties.isEmojiPresentation else { return nil }
                let character = String(scalar)
                return seen.insert(character).inserted ? character : nil
            }
        }
        let flags = Locale.Region.isoRegions
            .map(\.identifier)
            .filter { $0.count == 2 && $0.allSatisfy(\.isLetter) }
            .sorted()
            .compactMap { code -> String? in
                let scalars = code.uppercased().unicodeScalars.compactMap { Unicode.Scalar(0x1F1E6 + $0.value - 65) }
                return scalars.count == 2 ? String(String.UnicodeScalarView(scalars)) : nil
            }
        return [
            Category(id: "smileys", name: String(localized: "Smileys & People"), symbol: "face.smiling", emoji: emoji([
                0x1F600...0x1F64F, 0x1F910...0x1F92F, 0x1F970...0x1F97A, 0x1F9D0...0x1F9DF, 0x1FAE0...0x1FAE8,
                0x1F440...0x1F487, 0x1F90C...0x1F90F, 0x1F930...0x1F93A, 0x1FAF0...0x1FAF8,
            ])),
            Category(id: "nature", name: String(localized: "Animals & Nature"), symbol: "sun.max", emoji: emoji([
                0x1F400...0x1F43F, 0x1F980...0x1F9AE, 0x1F330...0x1F344, 0x1F300...0x1F320, 0x1FAB0...0x1FABD,
            ])),
            Category(id: "food", name: String(localized: "Food & Drink"), symbol: "cup.and.saucer", emoji: emoji([
                0x1F345...0x1F37F, 0x1F950...0x1F96F, 0x1F9C0...0x1F9CB, 0x1FAD0...0x1FADB,
            ])),
            Category(id: "activity", name: String(localized: "Activity"), symbol: "medal", emoji: emoji([
                0x1F380...0x1F393, 0x1F3A0...0x1F3CA, 0x1F3CF...0x1F3D3, 0x1F93C...0x1F94F, 0x26BD...0x26BE,
            ])),
            Category(id: "travel", name: String(localized: "Travel & Places"), symbol: "car", emoji: emoji([
                0x1F680...0x1F6FF, 0x1F3D4...0x1F3F0, 0x1F5FA...0x1F5FF, 0x26F0...0x26FD,
            ])),
            Category(id: "objects", name: String(localized: "Objects"), symbol: "gift", emoji: emoji([
                0x1F4A1...0x1F4FF, 0x1F50A...0x1F53D, 0x1F9E0...0x1F9FF, 0x1FA70...0x1FAAF, 0x231A...0x231B, 0x23F0...0x23F3,
            ])),
            Category(id: "symbols", name: String(localized: "Symbols"), symbol: "heart", emoji: emoji([
                0x1F493...0x1F49F, 0x1F4AF...0x1F4AF, 0x1F7E0...0x1F7EB, 0x2648...0x2653, 0x2705...0x2705,
                0x274C...0x2757, 0x2795...0x2797, 0x2B1B...0x2B55,
            ])),
            Category(id: "flags", name: String(localized: "Flags"), symbol: "flag", emoji: emoji([0x1F3C1...0x1F3C1, 0x1F6A9...0x1F6A9]) + flags),
        ]
    }()

    /// Every emoji, category after category: the grid with nothing searched.
    static let all = categories.flatMap(\.emoji)

    /// Each emoji with its lowercased Unicode name (a flag, its country's), worked out once.
    private static let names: [(emoji: String, name: String)] = all.map { ($0, name(of: $0)) }

    /// Emoji whose name has every word typed.
    static func search(_ query: String) -> [String] {
        let words = query.lowercased().split(separator: " ")
        return names.filter { entry in words.allSatisfy { entry.name.contains($0) } }.map(\.emoji)
    }

    private static func name(of emoji: String) -> String {
        let scalars = emoji.unicodeScalars
        if scalars.count == 2, let first = scalars.first, (0x1F1E6...0x1F1FF).contains(first.value) {
            let code = String(scalars.compactMap { Unicode.Scalar($0.value - 0x1F1E6 + 65).map(Character.init) })
            return (Locale.current.localizedString(forRegionCode: code) ?? code).lowercased() + " flag"
        }
        return (scalars.first?.properties.name ?? "").lowercased()
    }
}
