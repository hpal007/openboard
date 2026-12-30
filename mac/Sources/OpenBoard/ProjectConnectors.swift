import OpenBoardCore
import SwiftUI

/// Project Settings › Connectors: each installed connector that works per project, with a switch for
/// this project and its project settings. These save at once, like Settings, not with Save.
struct ProjectConnectorsSection: View {
    let model: AppModel
    let projectID: String

    private var connectors: [ConnectorInfo] {
        model.connectors.filter { !$0.projectSettings.isEmpty }
    }

    var body: some View {
        ForEach(connectors, id: \.id) { connector in
            ProjectConnectorGroup(model: model, connector: connector, projectID: projectID)
        }
    }
}

private struct ProjectConnectorGroup: View {
    let model: AppModel
    let connector: ConnectorInfo
    let projectID: String

    var body: some View {
        let chosen = model.connectorProject(connector, projectID: projectID)
        let isOn = chosen?.enabled ?? false
        Section {
            Toggle(isOn: Binding(
                get: { isOn },
                set: { model.setConnectorEnabled(connector, $0, projectID: projectID) }
            )) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(connector.name)
                    Text(isOn ? connector.summary : String(localized: "Off for this project"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            if isOn {
                ForEach(connector.projectSettings, id: \.key) { field in
                    ConnectorFieldRow(model: model, connector: connector, field: field, projectID: projectID,
                                      value: chosen?.values.first { $0.key == field.key },
                                      error: connector.lastRun.flatMap { $0.setting == field.key && !$0.error.isEmpty ? $0.error : nil })
                }
            }
        } header: {
            Text("Connector: \(connector.name)")
        } footer: {
            if isOn && !connector.enabled {
                Text("\(connector.name) itself is off: turn it on in Settings › Connectors.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }
}
