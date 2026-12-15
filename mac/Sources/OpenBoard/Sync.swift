import AppKit
import OpenBoardCore
import SwiftUI

/// Keeps this Mac in step with the person's other Macs. The work happens in the core (`core/src/sync/`):
/// it listens, finds the other Macs on Wi-Fi and Tailscale, and syncs in the background.
@Observable
final class SyncController {
    static let shared = SyncController()

    private(set) var status: SyncStatus?
    var message: String?
    @ObservationIgnored private var service: SyncService?

    var isAvailable: Bool { service != nil }
    /// Read live (it comes from memory), so the menu is right even when the command turned sync on.
    var isOn: Bool { service?.status().key != nil }

    func start(storePath: String) {
        guard service == nil else { return }
        do {
            service = try SyncService.start(storePath: storePath, deviceName: Host.current().localizedName ?? "Mac")
        } catch {
            message = error.userMessage
            return
        }
        refresh()
    }

    /// Stops the background work; the snapshot run uses it after it starts sync on its test store.
    func stop() {
        service?.stop()
        service = nil
        status = nil
    }

    /// Keeps `status` current while the Sync pane is open; the status comes from memory, not the store.
    func watch() async {
        while !Task.isCancelled {
            refresh()
            try? await Task.sleep(for: .seconds(3))
        }
    }

    func refresh() {
        status = service?.status()
    }

    func turnOn() {
        perform { _ = try $0.createKey() }
    }

    func join(key: String) {
        perform { try $0.join(key: key) }
    }

    func turnOff() {
        perform { try $0.turnOff() }
    }

    func changeKey() {
        perform { _ = try $0.changeKey() }
    }

    /// Copies the key for this Mac only: not to the other devices' Universal Clipboard, and marked
    /// concealed so clipboard managers leave it out of their history.
    func copy(key: String) {
        let pasteboard = NSPasteboard.general
        pasteboard.prepareForNewContents(with: .currentHostOnly)
        pasteboard.setString(key, forType: .string)
        pasteboard.setString("", forType: NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType"))
    }

    func setOtherDevices(_ text: String) {
        let addresses = text.split(whereSeparator: { $0 == "," || $0 == " " || $0.isNewline }).map(String.init)
        perform { try $0.setOtherDevices(addresses: addresses) }
    }

    func syncNow() {
        service?.syncNow()
    }

    private func perform(_ action: (SyncService) throws -> Void) {
        guard let service else { return }
        do {
            try action(service)
            message = nil
        } catch {
            message = error.userMessage
        }
        refresh()
    }
}

struct SyncSettings: View {
    private let sync = SyncController.shared
    @ViewState private var joinKey = ""
    @ViewState private var otherDevices = ""
    @ViewState private var confirmingTurnOff = false
    @ViewState private var confirmingNewKey = false
    @ViewState private var showingKey = false

    var body: some View {
        Form {
            if !sync.isAvailable {
                Section {
                    Text("Sync isn’t available for this data file.")
                        .foregroundStyle(.secondary)
                }
            } else if let key = sync.status?.key {
                syncing(key: key)
            } else {
                notSyncing
            }
            if let message = sync.message {
                Section {
                    Text(message).foregroundStyle(.red)
                }
            }
        }
        .formStyle(.grouped)
        .onAppear {
            sync.refresh()
            otherDevices = (sync.status?.otherDevices ?? []).joined(separator: ", ")
        }
        .task { await sync.watch() }
        .confirmationDialog("Turn off sync on this Mac?", isPresented: $confirmingTurnOff) {
            Button("Turn Off Sync", role: .destructive) { sync.turnOff() }
        } message: {
            Text("This Mac keeps its projects but stops getting changes from your other Macs.")
        }
        .confirmationDialog("Change the sync key?", isPresented: $confirmingNewKey) {
            Button("Change Key", role: .destructive) {
                sync.changeKey()
                showingKey = true
            }
        } message: {
            Text("Your other Macs stop syncing with this one until you enter the new key on each. A Mac you no longer have, or anyone who saw the old key, is left out.")
        }
    }

    @ViewBuilder private var notSyncing: some View {
        Section {
            Text("Keep your projects the same on all your Macs. They find each other on the same Wi-Fi or over Tailscale, with no account and no server.")
                .foregroundStyle(.secondary)
            HStack {
                Spacer()
                Button("Turn On Sync") { sync.turnOn() }
            }
        } header: {
            Text("First Mac")
        }
        Section {
            TextField(SettingEntry.syncKey.title, text: $joinKey, prompt: Text("XXXX-XXXX-XXXX-…"))
                .font(.body.monospaced())
                .settingAnchor(.syncKey)
            HStack {
                Spacer()
                Button("Join") { sync.join(key: joinKey) }
                    .disabled(joinKey.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        } header: {
            Text("Another Mac already syncs")
        } footer: {
            Text("Copy the key from Settings › Sync on that Mac. Both Macs keep what they have, and from then on share every change.")
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder private func syncing(key: String) -> some View {
        Section {
            LabeledContent(SettingEntry.syncKey.title) {
                if showingKey {
                    Text(key)
                        .font(.body.monospaced())
                        .textSelection(.enabled)
                } else {
                    Text(String(key.map { $0 == "-" ? Character("-") : Character("•") }))
                        .font(.body.monospaced())
                        .foregroundStyle(.secondary)
                }
            }
            .settingAnchor(.syncKey)
            HStack {
                Button("Change Key…") { confirmingNewKey = true }
                Spacer()
                Button(showingKey ? "Hide Key" : "Show Key") { showingKey.toggle() }
                Button("Copy Key") { sync.copy(key: key) }
                Button("Sync Now") { sync.syncNow() }
            }
        } footer: {
            Text("To add a Mac, open Settings › Sync on it and enter this key. Anyone with the key can read your projects. Changes from your other Macs show in each item’s History. An item deleted on one Mac is archived on the others.")
                .foregroundStyle(.secondary)
        }
        Section(SettingEntry.syncDevices.title) {
            let peers = sync.status?.peers ?? []
            if peers.isEmpty {
                Text("Looking for your other Macs on this Wi-Fi and on Tailscale…")
                    .foregroundStyle(.secondary)
                    .settingAnchor(.syncDevices)
            }
            if let nearby = sync.status?.otherKeysNearby, nearby > 0 {
                Text(nearby == 1
                    ? "A Mac on this network syncs with a different key. If it’s yours, check the key on it."
                    : "\(nearby) Macs on this network sync with a different key. If they’re yours, check the key on them.")
                    .foregroundStyle(.secondary)
            }
            ForEach(peers, id: \.deviceId) { peer in
                LabeledContent(peer.name) {
                    Text(Self.detail(peer))
                        .foregroundStyle(peer.error == nil ? Color.secondary : Color.red)
                }
            }
        }
        Section {
            LabeledContent("This Mac", value: sync.status?.deviceName ?? "")
            LabeledContent("Tailscale", value: sync.status?.tailscaleFound == true ? "Found" : "Not found")
            LabeledContent("Listening", value: sync.status?.listening == true ? "Yes" : "No, another copy has the port")
            TextField(SettingEntry.otherDevices.title, text: $otherDevices, prompt: Text("home-server, 100.64.0.7"))
                .onSubmit { sync.setOtherDevices(otherDevices) }
                .settingAnchor(.otherDevices)
        } footer: {
            Text("Names or addresses to try besides the Macs found on Wi-Fi and Tailscale, such as an always-on machine running `openboard sync serve`. Press Return to save.")
                .foregroundStyle(.secondary)
        }
        Section {
            HStack {
                Spacer()
                Button("Turn Off Sync…", role: .destructive) { confirmingTurnOff = true }
            }
            .settingAnchor(.turnOffSync)
        }
    }

    static func detail(_ peer: SyncPeer) -> String {
        if let error = peer.error { return "\(peer.via): \(error)" }
        guard let at = peer.lastSyncedAt else { return peer.via }
        let date = Date(timeIntervalSince1970: TimeInterval(at))
        return "\(peer.via) · synced \(date.formatted(.relative(presentation: .named)))"
    }
}
