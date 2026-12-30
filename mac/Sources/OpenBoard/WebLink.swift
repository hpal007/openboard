import Foundation

/// Addresses that came from outside the app (an import, a synced device, a connector, an agent) and may
/// open with a click. Anything else, such as `file://` or another app's scheme, isn't a link.
nonisolated enum WebLink {
    /// An `http` or `https` address with a host.
    static func url(_ text: String) -> URL? {
        guard let url = URL(string: text.trimmingCharacters(in: .whitespacesAndNewlines)),
              let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https",
              url.host()?.isEmpty == false
        else { return nil }
        return url
    }

    /// A link in notes: a web address or an email address, as on Windows.
    static func inNotes(_ text: String) -> URL? {
        if let url = url(text) { return url }
        guard let url = URL(string: text), url.scheme?.lowercased() == "mailto" else { return nil }
        return url
    }
}
