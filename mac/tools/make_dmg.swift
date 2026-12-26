import AppKit
import SwiftUI

@main
struct MakeDMG {
    static let canvasSize = CGSize(width: 640, height: 380)

    static func main() throws {
        let args = Array(CommandLine.arguments.dropFirst())
        switch args.first {
        case "--background" where args.count == 2:
            try MainActor.assumeIsolated {
                try renderBackground(to: URL(fileURLWithPath: args[1], isDirectory: true))
            }
        case "--dsstore" where args.count == 14:
            try writeDSStore(Array(args.dropFirst()))
        default:
            fail("usage: make_dmg --background <dir> | --dsstore <mount> <bg-rel> <app> <wx> <wy> <ww> <wh> <icon> <text> <ax> <ay> <apps-x> <apps-y>")
        }
    }

    @MainActor
    static func renderBackground(to folder: URL) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var renderError: Error?
        let render = {
            let view = DMGBackgroundView()
                .frame(width: canvasSize.width, height: canvasSize.height)
                .environment(\.colorScheme, .light)
            do {
                for (scale, name) in [(1.0, "background.png"), (2.0, "background@2x.png")] {
                    let renderer = ImageRenderer(content: view)
                    renderer.scale = scale
                    renderer.isOpaque = true
                    guard let image = renderer.cgImage,
                          let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
                    else { fail("could not render \(name)") }
                    try png.write(to: folder.appending(path: name))
                }
            } catch {
                renderError = error
            }
        }
        if let light = NSAppearance(named: .aqua) {
            light.performAsCurrentDrawingAppearance(render)
        } else {
            render()
        }
        if let renderError { throw renderError }
    }

    static func writeDSStore(_ args: [String]) throws {
        let mountDir = args[0]
        let bgURL = URL(fileURLWithPath: mountDir).appendingPathComponent(args[1])
        guard FileManager.default.fileExists(atPath: bgURL.path) else {
            fail("background file not found at \(bgURL.path)")
        }
        let appName = args[2]
        let ints = try args[3...6].map { try parse(Int.self, $0) }
        let iconSize = try parse(Double.self, args[7])
        let textSize = try parse(Double.self, args[8])
        let coords = try args[9...12].map { try parse(UInt32.self, $0) }

        let bookmark = try bgURL.bookmarkData(options: [.suitableForBookmarkFile], includingResourceValuesForKeys: nil, relativeTo: nil)
        let bwsp = try bplist([
            "ContainerShowSidebar": false,
            "ShowPathbar": false,
            "ShowSidebar": false,
            "ShowStatusBar": false,
            "ShowTabView": false,
            "ShowToolbar": false,
            "SidebarWidthTenElevenOrLater": 147.0,
            "WindowBounds": "{{\(ints[0]), \(ints[1])}, {\(ints[2]), \(ints[3])}}",
        ])
        let icvp = try bplist([
            "arrangeBy": "none",
            "backgroundColorBlue": 1.0,
            "backgroundColorGreen": 1.0,
            "backgroundColorRed": 1.0,
            "backgroundType": 2,
            "gridOffsetX": 0.0,
            "gridOffsetY": 0.0,
            "gridSpacing": 100.0,
            "iconSize": iconSize,
            "labelOnBottom": true,
            "showIconPreview": true,
            "showItemInfo": false,
            "textSize": textSize,
            "viewOptionsVersion": 1,
        ])

        let records: [(String, String, String, Data)] = [
            (".", "bwsp", "blob", bwsp),
            (".", "icvp", "blob", icvp),
            (".", "pBBk", "blob", bookmark),
            (".", "vSrn", "long", be(UInt32(1))),
            (".", "vstl", "type", Data("icnv".utf8)),
            (appName, "Iloc", "blob", iloc(coords[0], coords[1])),
            ("Applications", "Iloc", "blob", iloc(coords[2], coords[3])),
        ].sorted {
            let l = $0.0.lowercased(), r = $1.0.lowercased()
            return l != r ? l < r : $0.1 < $1.1
        }

        let data = buildDSStore(records: records)
        try data.write(to: URL(fileURLWithPath: mountDir).appendingPathComponent(".DS_Store"), options: .atomic)
    }

    static func buildDSStore(records: [(String, String, String, Data)]) -> Data {
        var leaf = be(UInt32(0)) + be(UInt32(records.count))
        for (name, code, type, payload) in records {
            let units = Array(name.utf16)
            leaf += be(UInt32(units.count))
            for u in units { leaf += be(u) }
            leaf += Data(code.utf8.prefix(4)) + Data(type.utf8.prefix(4))
            if type == "blob" { leaf += be(UInt32(payload.count)) }
            leaf += payload
        }

        var leafOrder: UInt32 = 12
        while (1 << leafOrder) < leaf.count { leafOrder += 1 }
        let leafSize = 1 << leafOrder
        leaf += Data(count: leafSize - leaf.count)

        let dsdbOffset: UInt32 = 0x20, dsdbOrder: UInt32 = 5
        let leafOffset = UInt32(leafSize)
        let rootOffset = UInt32(leafSize * 2), rootOrder: UInt32 = 11, rootSize: UInt32 = 1 << rootOrder

        var dsdb = Data()
        for value in [UInt32(2), 0, UInt32(records.count), 1, UInt32(leafSize)] { dsdb.append(be(value)) }
        dsdb.append(Data(count: 32 - dsdb.count))

        var root = Data()
        for value in [UInt32(3), 0, rootOffset | rootOrder, dsdbOffset | dsdbOrder, leafOffset | leafOrder] {
            root.append(be(value))
        }
        root.append(Data(count: (256 - 3) * 4))
        root.append(be(UInt32(1)))
        root.append(4)
        root.append(Data("DSDB".utf8))
        root.append(be(UInt32(1)))

        var free = [[UInt32]](repeating: [], count: 32)
        var cursor: UInt32 = 0x40
        while cursor < leafOffset {
            let o = UInt32(cursor.trailingZeroBitCount)
            free[Int(o)].append(cursor)
            cursor += 1 << o
        }
        let spanOrder = leafOrder + 2, span = UInt32(1 << spanOrder)
        cursor = rootOffset + rootSize
        while cursor < span {
            var o = UInt32(cursor.trailingZeroBitCount)
            while cursor + (1 << o) > span { o -= 1 }
            free[Int(o)].append(cursor)
            cursor += 1 << o
        }
        for o in Int(spanOrder)..<31 { free[o].append(UInt32(1 << o)) }
        for bucket in free {
            root.append(be(UInt32(bucket.count)))
            for off in bucket { root.append(be(off)) }
        }
        guard root.count <= Int(rootSize) else { fail("DS_Store root block overflow") }
        root.append(Data(count: Int(rootSize) - root.count))

        var file = Data(count: 4 + Int(rootOffset + rootSize))
        func put(_ at: Int, _ bytes: Data) { file.replaceSubrange(at..<(at + bytes.count), with: bytes) }
        put(0, be(UInt32(1)))
        put(4, Data("Bud1".utf8) + be(rootOffset) + be(rootSize) + be(rootOffset))
        put(4 + Int(dsdbOffset), dsdb)
        put(4 + Int(leafOffset), leaf)
        put(4 + Int(rootOffset), root)
        return file
    }

    static func iloc(_ x: UInt32, _ y: UInt32) -> Data {
        be(x) + be(y) + Data([0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00])
    }

    static func bplist(_ dict: [String: Any]) throws -> Data {
        try PropertyListSerialization.data(fromPropertyList: dict, format: .binary, options: 0)
    }

    static func be<T: FixedWidthInteger>(_ v: T) -> Data {
        var x = v.bigEndian
        return Data(bytes: &x, count: MemoryLayout<T>.size)
    }

    static func parse<T: LosslessStringConvertible>(_ type: T.Type, _ s: String) throws -> T {
        guard let v = T(s) else { fail("invalid \(type): \(s)") }
        return v
    }

    static func fail(_ message: String) -> Never {
        FileHandle.standardError.write(Data((message + "\n").utf8))
        exit(1)
    }
}

private struct DMGBackgroundView: View {
    var body: some View {
        ZStack {
            Color.white
            HStack(spacing: 0) {
                lane(symbol: "circle.dashed", color: .black.opacity(0.45), title: "Backlog", count: 1, dropZone: false)
                arrow
                lane(symbol: "checkmark.circle.fill", color: Color(red: 0.16, green: 0.72, blue: 0.32), title: "Done", count: 0, dropZone: true)
            }
        }
    }

    private func lane(symbol: String, color: Color, title: String, count: Int, dropZone: Bool) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: symbol)
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(color)
                Text(title)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(.black.opacity(0.86))
                Text("\(count)")
                    .font(.system(size: 11, weight: .semibold).monospacedDigit())
                    .foregroundStyle(.black.opacity(0.54))
                    .padding(.horizontal, 6)
                    .frame(minWidth: 20, minHeight: 18)
                    .background(Capsule().fill(.black.opacity(0.075)))
                Spacer(minLength: 4)
                ForEach(["plus", "ellipsis"], id: \.self) { icon in
                    Image(systemName: icon)
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(.black.opacity(0.54))
                        .frame(width: 22, height: 22)
                        .background(Circle().fill(.white.opacity(0.85)).overlay(Circle().strokeBorder(.black.opacity(0.09), lineWidth: 0.75)))
                }
            }
            .padding(.horizontal, 12)
            .padding(.top, 12)
            .padding(.bottom, 10)

            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(dropZone ? .white.opacity(0.35) : .white)
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(
                            .black.opacity(dropZone ? 0.18 : 0.075),
                            style: dropZone ? StrokeStyle(lineWidth: 1.25, dash: [5, 5]) : StrokeStyle(lineWidth: 1)
                        )
                )
                .shadow(color: dropZone ? .clear : .black.opacity(0.045), radius: 4, y: 1.5)
                .frame(maxWidth: .infinity)
                .frame(height: 236)
                .padding(.horizontal, 10)

            Spacer(minLength: 8)

            HStack(spacing: 5) {
                Image(systemName: "plus").font(.system(size: 11, weight: .medium))
                Text("New task").font(.system(size: 12, weight: .medium))
            }
            .foregroundStyle(.black.opacity(0.38))
            .padding(.horizontal, 14)
            .padding(.bottom, 14)
        }
        .frame(width: 248, height: 340)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Color(red: 0.945, green: 0.945, blue: 0.955))
                .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(.black.opacity(0.06), lineWidth: 1))
        )
    }

    private var arrow: some View {
        VStack(spacing: 0) {
            Spacer().frame(height: 150)
            Path { path in
                path.move(to: CGPoint(x: 0, y: 12))
                path.addLine(to: CGPoint(x: 42, y: 12))
                path.move(to: CGPoint(x: 32, y: 2))
                path.addLine(to: CGPoint(x: 43, y: 12))
                path.addLine(to: CGPoint(x: 32, y: 22))
            }
            .stroke(
                LinearGradient(colors: [.black.opacity(0.16), .black.opacity(0.52)], startPoint: .leading, endPoint: .trailing),
                style: StrokeStyle(lineWidth: 3.25, lineCap: .round, lineJoin: .round)
            )
            .frame(width: 44, height: 24)
            Spacer()
        }
        .frame(width: 104, height: 340)
    }
}
