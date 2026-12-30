import AppKit
import OpenBoardCore
import SwiftUI

/// A table from outside values to OpenBoard ones, like OpenProject statuses to lanes.
struct MappingField: View {
    let label: String
    let mapping: [String: String]
    let save: ([String: String]) -> Void
    @ViewState private var newKey = ""
    @ViewState private var newValue = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label)
            ForEach(mapping.keys.sorted(), id: \.self) { key in
                HStack {
                    Text(key)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Image(systemName: "arrow.forward")
                        .foregroundStyle(.tertiary)
                    Text(mapping[key] ?? "")
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button {
                        var edited = mapping
                        edited[key] = nil
                        save(edited)
                    } label: {
                        Image(systemName: "minus.circle")
                    }
                    .help("Remove")
                }
            }
            HStack {
                TextField("From", text: $newKey, prompt: Text("From"))
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
                Image(systemName: "arrow.forward")
                    .foregroundStyle(.tertiary)
                TextField("To", text: $newValue, prompt: Text("To"))
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
                Button("Add") {
                    var edited = mapping
                    edited[newKey.trimmingCharacters(in: .whitespaces)] = newValue.trimmingCharacters(in: .whitespaces)
                    save(edited)
                    newKey = ""
                    newValue = ""
                }
                .disabled(newKey.trimmingCharacters(in: .whitespaces).isEmpty || newValue.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
    }
}
