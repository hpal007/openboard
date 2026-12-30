import Foundation
import XCTest
@testable import OpenBoard

/// The translations beside the app: `Resources/<language>.lproj/Localizable.strings`, with the English
/// text as the key, and `Localizable.stringsdict` for texts with a count in languages with more than
/// one plural form.
final class LocalizationTests: XCTestCase {
    private static let mac = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

    /// Each text of each language, in all its forms.
    private func languages() throws -> [String: [String: [String]]] {
        let resources = Self.mac.appending(path: "Resources")
        let folders = try FileManager.default.contentsOfDirectory(at: resources, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "lproj" }
        return try Dictionary(uniqueKeysWithValues: folders.map { folder in
            let data = try Data(contentsOf: folder.appending(path: "Localizable.strings"))
            let texts = try PropertyListSerialization.propertyList(from: data, format: nil)
            var all = try XCTUnwrap(texts as? [String: String]).mapValues { [$0] }
            if let counted = NSDictionary(contentsOf: folder.appending(path: "Localizable.stringsdict")) as? [String: [String: Any]] {
                for (key, entry) in counted {
                    XCTAssertNil(all[key], "\(folder.lastPathComponent) has “\(key)” twice")
                    let forms = try XCTUnwrap(entry["count"] as? [String: String])
                    let needed = switch folder.lastPathComponent {
                    case "ar.lproj": ["zero", "one", "two", "few", "many", "other"]
                    case "fr.lproj": ["one", "other"]
                    default: ["one", "few", "many", "other"]
                    }
                    all[key] = try needed.map { try XCTUnwrap(forms[$0], key) }
                }
            }
            return (folder.deletingPathExtension().lastPathComponent, all)
        })
    }

    /// The type each argument is read as, by its place: `%2$@ of %1$lld` gives `[1: "lld", 2: "@"]`.
    private func arguments(_ text: String) -> [Int: Substring] {
        var found: [Int: Substring] = [:]
        for (index, match) in text.matches(of: /%(?:(\d+)\$)?(@|lld|u)/).enumerated() {
            found[match.1.flatMap { Int($0) } ?? index + 1] = match.2
        }
        return found
    }

    func testEveryLanguageHasTheSameTextsWithArgumentsThatFit() throws {
        let languages = try languages()
        XCTAssertFalse(languages.isEmpty)
        let keys = Set(languages.values.flatMap(\.keys))
        for (language, texts) in languages {
            XCTAssertEqual(keys.subtracting(texts.keys).sorted(), [], "\(language) misses these")
            for (key, text) in texts.flatMap({ key, forms in forms.map { (key, $0) } }) {
                XCTAssertFalse(text.isEmpty, "\(language): \(key)")
                let given = arguments(key)
                for (place, type) in arguments(text) {
                    XCTAssertEqual(given[place], type, "\(language): \(key)")
                }
            }
        }
    }

    func testUkrainianCountsHaveThreeForms() throws {
        let folder = Self.mac.appending(path: "Resources/uk.lproj")
        let bundle = try XCTUnwrap(Bundle(url: folder))
        let shown = [1, 21, 3, 24, 5, 12, 100].map { count in
            String(format: bundle.localizedString(forKey: "%lld items", value: nil, table: nil), locale: Locale(identifier: "uk"), count)
        }
        XCTAssertEqual(shown, ["1 елемент", "21 елемент", "3 елементи", "24 елементи", "5 елементів", "12 елементів", "100 елементів"])
    }

    func testArabicCountsHaveSixForms() throws {
        let folder = Self.mac.appending(path: "Resources/ar.lproj")
        let bundle = try XCTUnwrap(Bundle(url: folder))
        let shown = [0, 1, 2, 3, 103, 11, 99, 100].map { count in
            String(format: bundle.localizedString(forKey: "%lld items", value: nil, table: nil), locale: Locale(identifier: "ar"), count)
        }
        XCTAssertEqual(Set(shown.map { $0.filter(\.isLetter) }).count, 5)
        XCTAssertEqual(shown[3].filter(\.isLetter), shown[4].filter(\.isLetter))
        XCTAssertEqual(shown[5].filter(\.isLetter), shown[6].filter(\.isLetter))
    }

    @MainActor func testTheLanguageSettingKeepsAChoiceAndReturnsToTheSystem() throws {
        let suite = "openboard-language-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let language = AppLanguage(defaults: defaults, domain: suite, available: ["vi", "Base", "en", "pt-BR", "vi", "pt-BR"])
        XCTAssertEqual(language.available, ["en", "pt-BR", "vi"])
        XCTAssertEqual(language.available.map { AppLanguage.name(of: $0) }, ["English", "Português (Brasil)", "Tiếng Việt"])
        // The system's own list is in every settings object, and isn't a choice.
        XCTAssertEqual(language.chosen, AppLanguage.system)

        language.chosen = "pt-BR"
        XCTAssertEqual(language.chosen, "pt-BR")
        XCTAssertEqual(defaults.stringArray(forKey: "AppleLanguages"), ["pt-BR"])

        // As System Settings writes it, with a region, and with a language the app doesn't have.
        defaults.set(["vi-VN", "en"], forKey: "AppleLanguages")
        XCTAssertEqual(language.chosen, "vi")
        defaults.set(["fr-FR"], forKey: "AppleLanguages")
        XCTAssertEqual(language.chosen, AppLanguage.system)

        language.chosen = AppLanguage.system
        XCTAssertNil(defaults.persistentDomain(forName: suite)?["AppleLanguages"])
    }

    func testTheAppSaysWhichLanguagesItHas() throws {
        let plist = try String(contentsOf: Self.mac.appending(path: "Info.plist.in"), encoding: .utf8)
        for language in try languages().keys {
            XCTAssertTrue(plist.contains("<string>\(language)</string>"), language)
        }
    }
}
