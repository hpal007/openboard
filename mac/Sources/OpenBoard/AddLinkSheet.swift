import OpenBoardCore
import SwiftUI

struct LinkCandidate: Identifiable, Equatable {
    let task: TaskItem
    let identifier: String
    let projectName: String

    var id: String { task.id }

    func matches(_ words: [Substring]) -> Bool {
        guard !words.isEmpty else { return true }
        let haystack = "\(identifier) \(task.title) \(projectName)".lowercased()
        return words.allSatisfy { haystack.contains($0) }
    }
}

/// Modal sheet to link a work item to another open item (`blocks` or `relates`) or external `evidence`.
struct AddLinkSheet: View {
    let model: AppModel
    let task: TaskItem

    @ViewState private var kind: LinkKind = .blocks
    @ViewState private var candidates: [LinkCandidate] = []
    @ViewState private var query = ""
    @ViewState private var targetTaskID: String = ""
    @ViewState private var reference = ""
    @Environment(\.dismiss) private var dismiss

    private var filteredCandidates: [LinkCandidate] {
        let words = query.lowercased().split(whereSeparator: \.isWhitespace)
        return candidates.filter { $0.matches(words) }
    }

    private var canAdd: Bool {
        if kind == .evidence {
            return !reference.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
        return !targetTaskID.isEmpty && filteredCandidates.contains(where: { $0.id == targetTaskID })
    }

    var body: some View {
        let items = filteredCandidates
        VStack(alignment: .leading, spacing: 14) {
            Text("Add Link to \(model.identifier(of: task))")
                .font(.headline)

            Picker("Kind", selection: $kind) {
                Text("Blocks (this item blocks another)").tag(LinkKind.blocks)
                Text("Relates to (another work item)").tag(LinkKind.relates)
                Text("Evidence (URL or file path)").tag(LinkKind.evidence)
            }
            .labelsHidden()
            .frame(maxWidth: .infinity, alignment: .leading)

            if kind == .evidence {
                TextField("https://… or /path/to/file", text: $reference)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit(submit)
            } else if candidates.isEmpty {
                Text("No open work items available to link.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        Image(systemName: "magnifyingglass")
                            .foregroundStyle(.secondary)
                        TextField("Search open work items…", text: $query)
                            .textFieldStyle(.plain)
                            .onSubmit(submit)
                        if !query.isEmpty {
                            Button {
                                query = ""
                            } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .foregroundStyle(.tertiary)
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("Clear search")
                        }
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 7)
                    .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(.quaternary.opacity(0.45)))

                    if items.isEmpty {
                        Text("No matches for “\(query)”.")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, minHeight: 180)
                    } else {
                        ScrollView {
                            LazyVStack(spacing: 2) {
                                ForEach(items) { candidate in
                                    let selected = candidate.id == targetTaskID
                                    Button {
                                        targetTaskID = candidate.id
                                    } label: {
                                        HStack(spacing: 8) {
                                            StatusIcon(status: candidate.task.status)
                                            Text(candidate.identifier)
                                                .font(.system(size: 12, weight: .medium).monospacedDigit())
                                                .foregroundStyle(.secondary)
                                            Text(candidate.task.title)
                                                .lineLimit(1)
                                                .truncationMode(.tail)
                                            Spacer(minLength: 6)
                                            if candidate.task.projectId != task.projectId {
                                                Text(candidate.projectName)
                                                    .font(.caption)
                                                    .foregroundStyle(.secondary)
                                                    .lineLimit(1)
                                            }
                                            if selected {
                                                Image(systemName: "checkmark")
                                                    .font(.system(size: 11, weight: .semibold))
                                                    .foregroundStyle(Color.accentColor)
                                            }
                                        }
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 6)
                                        .frame(maxWidth: .infinity, alignment: .leading)
                                        .background(
                                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                                .fill(selected ? Color.accentColor.opacity(0.16) : Color.clear)
                                        )
                                        .contentShape(Rectangle())
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                            .padding(4)
                        }
                        .frame(height: 180)
                        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(.quaternary.opacity(0.28)))
                        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(.separator.opacity(0.6)))
                    }
                }
            }

            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .glassButton()
                Button("Add", action: submit)
                    .keyboardShortcut(.defaultAction)
                    .glassButton(prominent: true)
                    .disabled(!canAdd)
            }
        }
        .padding(20)
        .frame(width: 440)
        .alert("Something Went Wrong", isPresented: isPresent(model, \.errorMessage), presenting: model.errorMessage) { _ in
            Button("OK") {}
        } message: { message in
            Text(message)
        }
        .onAppear {
            if candidates.isEmpty {
                candidates = model.openLinkCandidates(excluding: task.id)
            }
            if targetTaskID.isEmpty, let first = candidates.first {
                targetTaskID = first.id
            }
        }
        .onChange(of: query) {
            let matches = filteredCandidates
            if !matches.contains(where: { $0.id == targetTaskID }) {
                targetTaskID = matches.first?.id ?? ""
            }
        }
    }

    private func submit() {
        guard canAdd else { return }
        let ok = if kind == .evidence {
            model.createItemLink(
                sourceItemID: task.id,
                kind: kind,
                targetItemID: nil,
                targetRef: reference.trimmingCharacters(in: .whitespacesAndNewlines)
            )
        } else {
            model.createItemLink(
                sourceItemID: task.id,
                kind: kind,
                targetItemID: targetTaskID,
                targetRef: nil
            )
        }
        if ok { dismiss() }
    }
}
