import SwiftUI

struct StoreRow: View {
    let launcher: Discovery.Launcher
    let busy: Bool
    let perform: (DiscoveryClient.LauncherAction) -> Void
    @State private var confirmingInstall = false
    @State private var confirmingDelete = false

    private var symbolName: String {
        switch launcher.id {
        case "steam": return "gamecontroller.fill"
        case "gog-galaxy": return "sparkles.rectangle.stack.fill"
        case "epic-games": return "bolt.shield.fill"
        case "battle-net": return "flame.fill"
        case "ea-app": return "play.square.stack.fill"
        case "ubisoft-connect": return "globe.americas.fill"
        case "rockstar-games": return "star.square.fill"
        default: return "shippingbox.fill"
        }
    }

    var body: some View {
        HStack(spacing: 14) {
            if launcher.id == "steam",
               let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.valvesoftware.steam") {
                Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
                    .resizable().frame(width: 44, height: 44).accessibilityHidden(true)
            } else {
                Image(systemName: symbolName)
                    .font(.title3).foregroundStyle(.white)
                    .frame(width: 44, height: 44)
                    .background(launcher.installed ? Color.blue.gradient : Color.gray.gradient,
                                in: .rect(cornerRadius: 10))
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 3) {
                Text(launcher.name).font(.system(size: 15, weight: .medium))
                Text(launcher.installed ? "Windows · Installed in Cellar" : "Windows · Available")
                    .font(.callout).foregroundStyle(.secondary)
            }
            Spacer()
            if busy {
                ProgressView().controlSize(.small)
            } else if !launcher.installed {
                Button("Install") { confirmingInstall = true }
                    .buttonStyle(.borderedProminent)
                    .alert("Install \(launcher.name)?", isPresented: $confirmingInstall) {
                        Button("Cancel", role: .cancel) {}
                        Button("Install") { perform(.install) }
                    } message: {
                        Text("PortCellar will download the vendor installer over HTTPS into an isolated Cellar container and run setup.")
                    }
            } else {
                Button("Open") { perform(.open) }
                    .buttonStyle(.borderedProminent)
                Menu {
                    if let client = launcher.clientPath {
                        Button("Show in Finder", systemImage: "folder") {
                            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: client)])
                        }
                    }
                    Divider()
                    Button("Delete Store…", systemImage: "trash", role: .destructive) {
                        confirmingDelete = true
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .menuStyle(.borderlessButton)
                .frame(width: 24)
                .confirmationDialog("Delete \(launcher.name)?", isPresented: $confirmingDelete) {
                    Button("Back Up Saves & Delete", role: .destructive) {
                        perform(.delete(backupSaves: true))
                    }
                    Button("Delete Everything", role: .destructive) {
                        perform(.delete(backupSaves: false))
                    }
                    Button("Cancel", role: .cancel) {}
                } message: {
                    Text("PortCellar will stop running Wine processes and remove this isolated container cleanly.")
                }
            }
        }
        .padding(.vertical, 6).padding(.horizontal, 8)
    }
}
