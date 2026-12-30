import AppKit
import OpenBoardCore
import SwiftUI

struct ViewedCommit: Identifiable {
    let details: CommitDetails
    var id: String { details.id }
}

extension AppModel {
    func openCommit(projectID: String, id: String) {
        guard let details = attempt({ try store.commitDetails(projectId: projectID, id: id) }) else { return }
        switch defaults.choice(SettingKey.commitDestination, default: CommitDestination.openboard) {
        case .openboard:
            commitBeingViewed = ViewedCommit(details: details)
        case .github:
            guard let address = details.githubUrl, let url = URL(string: address) else {
                errorMessage = String(localized: "This repository has no GitHub origin. Choose OpenBoard in Settings to view the local commit.")
                return
            }
            NSWorkspace.shared.open(url)
        case .gitnav:
            var components = URLComponents()
            components.scheme = "gitnav"
            components.host = "commit"
            components.queryItems = [URLQueryItem(name: "repository", value: details.repository), URLQueryItem(name: "id", value: details.id)]
            guard let url = components.url, NSWorkspace.shared.urlForApplication(toOpen: url) != nil else {
                errorMessage = String(localized: "Install a GitNav version with commit-link support, or choose OpenBoard in Settings.")
                return
            }
            NSWorkspace.shared.open(url)
        }
    }
}

struct CommitDetailSheet: View {
    let commit: ViewedCommit
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Commit \(CommitIDPresentation.short(commit.id))").font(.headline)
                Spacer()
                Button { CommitIDPresentation.copy(commit.id) } label: { Image(systemName: "document.on.document") }
                    .buttonStyle(.plain).help("Copy full commit ID")
            }
            ScrollView {
                Text(commit.details.text)
                    .font(.system(.body, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack { Spacer(); Button("Done") { dismiss() }.keyboardShortcut(.defaultAction) }
        }
        .padding(20)
        .frame(width: 760, height: 520)
    }
}
