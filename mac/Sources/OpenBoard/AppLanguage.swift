import Foundation

/// The language chosen for the app alone. It is kept where macOS keeps it (`AppleLanguages` in the app's
/// own settings), so Settings here and System Settings › Language & Region show the same choice, and
/// macOS applies it the next time the app opens.
struct AppLanguage {
    /// The value of the picker while the app follows the system.
    static let system = ""

    private static let key = "AppleLanguages"

    let defaults: UserDefaults
    /// The app's own domain in `defaults`: the system's language list has the same key in the global one.
    let domain: String
    /// The languages the app has, as codes like `pt-BR`.
    let available: [String]

    init(defaults: UserDefaults, domain: String, available: [String] = Bundle.main.localizations) {
        self.defaults = defaults
        self.domain = domain
        // The bundle names a language twice when it has both a folder and a line in `CFBundleLocalizations`.
        self.available = Set(available).filter { $0 != "Base" }
            .sorted { Self.name(of: $0).localizedStandardCompare(Self.name(of: $1)) == .orderedAscending }
    }

    /// One of `available`, or `system`. A choice made in System Settings may name a region (`pt-PT`) or a
    /// language the app lacks, which leaves the app as the system has it.
    var chosen: String {
        get {
            guard let first = (defaults.persistentDomain(forName: domain)?[Self.key] as? [String])?.first else { return Self.system }
            let language = Locale.Language(identifier: first).languageCode
            return available.first { $0 == first }
                ?? available.first { Locale.Language(identifier: $0).languageCode == language }
                ?? Self.system
        }
        nonmutating set {
            if newValue == Self.system {
                defaults.removeObject(forKey: Self.key)
            } else {
                defaults.set([newValue], forKey: Self.key)
            }
        }
    }

    /// Lays the app out from the right in a right-to-left language. macOS does that only when the whole system
    /// is in one, not for a language chosen for the app alone. Before AppKit starts, and for this run only.
    static func mirrorIfNeeded(_ defaults: UserDefaults = .standard) {
        let code = Bundle.main.preferredLocalizations.first ?? "en"
        let isMirrored = Locale.Language(identifier: code).characterDirection == .rightToLeft
        var domain = defaults.volatileDomain(forName: UserDefaults.argumentDomain)
        domain["AppleTextDirection"] = isMirrored
        domain["NSForceRightToLeftWritingDirection"] = isMirrored
        defaults.setVolatileDomain(domain, forName: UserDefaults.argumentDomain)
    }

    /// The language in its own words, so it can be found from any other: "Tiếng Việt".
    static func name(of code: String) -> String {
        let locale = Locale(identifier: code)
        let name = locale.localizedString(forIdentifier: code) ?? code
        return name.prefix(1).uppercased(with: locale) + name.dropFirst()
    }
}

extension String {
    /// A title as it reads inside a sentence: "Bug" gives "bug", but German writes nouns with a capital.
    var insideSentence: String {
        Bundle.main.preferredLocalizations.first == "de" ? self : lowercased()
    }
}
