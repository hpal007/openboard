// swift-tools-version: 6.2
import Foundation
import PackageDescription

let packageRoot = URL(fileURLWithPath: #filePath).deletingLastPathComponent().path
let rustCoreLibrary = "\(packageRoot)/core/target/release/libopenboard_core.a"
// Release builds optimize for size; build.sh retries with -O if a compiler crashes on that.
let releaseOptimization = ProcessInfo.processInfo.environment["OPENBOARD_SWIFT_OPTIMIZE"] ?? "-Osize"

let package = Package(
    name: "OpenBoard",
    platforms: [.macOS(.v15)],
    targets: [
        .target(
            name: "OpenBoardCoreFFI",
            linkerSettings: [
                // A full path, not -l: the same folder also holds the .dylib, which the linker would prefer.
                .unsafeFlags([rustCoreLibrary]),
                .linkedLibrary("iconv"),
                // The core uses the system's SQLite (see core/Cargo.toml).
                .linkedLibrary("sqlite3"),
            ]
        ),
        .target(
            name: "OpenBoardCore",
            dependencies: ["OpenBoardCoreFFI"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .executableTarget(
            name: "OpenBoard",
            dependencies: ["OpenBoardCore"],
            swiftSettings: [
                .defaultIsolation(MainActor.self),
                // Smaller code; SwiftUI does the heavy drawing, so the app's own code isn't hot.
                .unsafeFlags([releaseOptimization], .when(configuration: .release)),
            ]
        ),
        .testTarget(name: "OpenBoardTests", dependencies: ["OpenBoard"]),
    ]
)
