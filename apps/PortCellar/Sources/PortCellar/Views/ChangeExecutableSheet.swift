import SwiftUI

struct ChangeExecutableSheet: View {
    let entry: Discovery.Entry
    let onSaved: (_ launchAfterSave: Bool) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var info: InstallationInfo?
    @State private var candidates: [ExecutableCandidate] = []
    @State private var selectedPath = ""
    @State private var loading = true
    @State private var saving = false
    @State private var error: String?

    private var gameDirURL: URL? {
        info.map { URL(fileURLWithPath: $0.gameDir) }
    }

    private var trimmedPath: String {
        selectedPath.trimmingCharacters(in: .whitespaces)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Choose Launch Executable")
                .font(.title2.bold())
            Text("Pick which Windows executable Cellar launches for \(entry.name). If one executable doesn’t work, switch here and try another.")
                .font(.callout).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            ScrollView {
                ExecutablePickerSection(
                    baseDirectory: gameDirURL,
                    candidates: candidates,
                    scanning: loading,
                    currentPath: info?.windowsExe,
                    selectedPath: $selectedPath
                )
                .padding(.vertical, 2)
            }
            .frame(maxHeight: 280)

            if let error {
                Text(error).foregroundStyle(.red).font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(saving ? "Saving…" : "Save") {
                    save(launchAfter: false)
                }
                .disabled(saving || loading || trimmedPath.isEmpty)
                Button(saving ? "Saving…" : "Save & Play") {
                    save(launchAfter: true)
                }
                .buttonStyle(.borderedProminent)
                .disabled(saving || loading || trimmedPath.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 520)
        .task {
            await loadInfoAndCandidates()
        }
    }

    private func loadInfoAndCandidates() async {
        loading = true
        error = nil
        do {
            let loaded = try await DiscoveryClient.installationInfo(root: entry.path)
            info = loaded
            selectedPath = loaded.windowsExe
            let dir = URL(fileURLWithPath: loaded.gameDir)
            let found = await Task.detached { ExecutableDiscovery.scan(in: dir) }.value
            if !Task.isCancelled {
                candidates = found
            }
        } catch {
            self.error = error.localizedDescription
        }
        loading = false
    }

    private func save(launchAfter: Bool) {
        saving = true
        error = nil
        let target = trimmedPath
        Task {
            defer { saving = false }
            do {
                try await DiscoveryClient.setExecutable(root: entry.path, exe: target)
                onSaved(launchAfter)
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}
