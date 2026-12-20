import SwiftUI

struct SteamStorageSheet: View {
    let onChanged: () -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var drives: [SteamLibraryDrive] = []
    @State private var loading = true
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Steam Storage Drives")
                .font(.title2.bold())
            Text("Map a folder on an external SSD as a Windows drive inside Steam. Games installed there appear automatically in Cellar.")
                .font(.callout).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            GroupBox {
                if loading {
                    HStack {
                        Spacer()
                        ProgressView().controlSize(.small)
                        Spacer()
                    }
                    .padding(.vertical, 18)
                } else if drives.isEmpty {
                    VStack(spacing: 6) {
                        Image(systemName: "externaldrive.badge.plus")
                            .font(.title2).foregroundStyle(.secondary)
                        Text("No external drives linked yet.")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 18)
                } else {
                    VStack(spacing: 8) {
                        ForEach(drives) { drive in
                            HStack(spacing: 10) {
                                Text(drive.windowsRoot)
                                    .font(.system(.callout, design: .monospaced).bold())
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 3)
                                    .background(Color.accentColor.opacity(0.14), in: RoundedRectangle(cornerRadius: 6))
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(drive.path)
                                        .font(.callout)
                                        .lineLimit(1)
                                        .truncationMode(.middle)
                                    Text(drive.mounted ? "Connected" : "Disconnected")
                                        .font(.caption)
                                        .foregroundStyle(drive.mounted ? .green : .orange)
                                }
                                Spacer()
                                if drive.mounted {
                                    Button("Show in Finder", systemImage: "folder") {
                                        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: drive.path)])
                                    }
                                    .labelStyle(.iconOnly)
                                    .buttonStyle(.borderless)
                                    .help("Show in Finder")
                                }
                                Button("Remove", systemImage: "trash") {
                                    remove(drive: drive.drive)
                                }
                                .labelStyle(.iconOnly)
                                .buttonStyle(.borderless)
                                .foregroundStyle(.red)
                                .disabled(busy)
                                .help("Unlink drive (keeps all game files on disk)")
                            }
                            .padding(.vertical, 4)
                        }
                    }
                    .padding(4)
                }
            }

            Text("After adding a drive, open Steam → Settings → Storage → Add Drive and select the new drive letter (e.g. \(drives.first?.windowsRoot ?? "E:\\")). Removing a drive here only unlinks it and never deletes your games.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            if let error {
                Text(error).foregroundStyle(.red).font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack {
                Button("Add External Drive / Folder…", systemImage: "plus", action: pickFolder)
                    .disabled(busy)
                Spacer()
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 520)
        .task { await reload() }
    }

    private func reload() async {
        loading = true
        do {
            drives = try await DiscoveryClient.steamLibraries()
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
        loading = false
    }

    private func pickFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "Link for Steam"
        panel.message = "Choose or create a folder on your external SSD (for example, SteamLibrary)."
        if panel.runModal() == .OK, let url = panel.url {
            busy = true
            error = nil
            Task {
                defer { busy = false }
                do {
                    try await DiscoveryClient.addSteamLibrary(path: url.path)
                    drives = try await DiscoveryClient.steamLibraries()
                    onChanged()
                } catch {
                    self.error = error.localizedDescription
                }
            }
        }
    }

    private func remove(drive: String) {
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                try await DiscoveryClient.removeSteamLibrary(drive: drive)
                drives = try await DiscoveryClient.steamLibraries()
                onChanged()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}
