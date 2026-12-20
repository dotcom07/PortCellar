import SwiftUI

struct StoreRow: View {
    let launcher: Discovery.Launcher
    var busyLabel: String? = nil
    var onManageStorage: (() -> Void)? = nil
    let perform: (DiscoveryClient.LauncherAction) -> Void
    @State private var exeIcon: CGImage?
    @State private var confirmingInstall = false
    @State private var confirmingDelete = false

    private var macAppBundleIds: [String] {
        switch launcher.id {
        case "steam": return ["com.valvesoftware.steam"]
        case "gog-galaxy": return ["com.gog.galaxy"]
        case "epic-games": return ["com.epicgames.EpicGamesLauncher"]
        case "battle-net": return ["net.battle.app", "net.battle.bootstrapper"]
        case "ea-app": return ["com.ea.mac.eaapp"]
        default: return []
        }
    }

    private var localMacAppIcon: NSImage? {
        // Use a locally installed Mac client only for artwork; its presence says nothing about Wine.
        for bundleId in macAppBundleIds {
            if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleId) {
                return NSWorkspace.shared.icon(forFile: url.path)
            }
        }
        return nil
    }

    private var badgeStyle: (symbol: String, top: Color, bottom: Color) {
        switch launcher.id {
        case "steam":
            return ("gamecontroller.fill",
                    Color(red: 0.16, green: 0.28, blue: 0.42),
                    Color(red: 0.09, green: 0.15, blue: 0.24))
        case "gog-galaxy":
            return ("sparkles",
                    Color(red: 0.58, green: 0.22, blue: 0.85),
                    Color(red: 0.36, green: 0.13, blue: 0.62))
        case "epic-games":
            return ("bolt.shield.fill",
                    Color(red: 0.24, green: 0.26, blue: 0.30),
                    Color(red: 0.12, green: 0.13, blue: 0.16))
        case "battle-net":
            return ("flame.fill",
                    Color(red: 0.05, green: 0.56, blue: 0.88),
                    Color(red: 0.09, green: 0.30, blue: 0.68))
        case "ea-app":
            return ("play.fill",
                    Color(red: 0.90, green: 0.24, blue: 0.22),
                    Color(red: 0.72, green: 0.12, blue: 0.18))
        case "ubisoft-connect":
            return ("globe.americas.fill",
                    Color(red: 0.15, green: 0.38, blue: 0.88),
                    Color(red: 0.10, green: 0.20, blue: 0.58))
        case "rockstar-games":
            return ("star.fill",
                    Color(red: 0.95, green: 0.65, blue: 0.10),
                    Color(red: 0.78, green: 0.42, blue: 0.05))
        default:
            return ("shippingbox.fill", Color.indigo, Color.blue)
        }
    }

    var body: some View {
        HStack(spacing: 14) {
            Group {
                if let exeIcon {
                    Image(decorative: exeIcon, scale: 2)
                        .resizable()
                        .scaledToFit()
                } else if let macIcon = localMacAppIcon {
                    Image(nsImage: macIcon)
                        .resizable()
                        .scaledToFit()
                } else {
                    let style = badgeStyle
                    RoundedRectangle(cornerRadius: 10)
                        .fill(LinearGradient(
                            colors: [style.top, style.bottom],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        ))
                        .overlay(
                            Image(systemName: style.symbol)
                                .font(.system(size: 19, weight: .semibold))
                                .foregroundStyle(.white)
                        )
                        .opacity(launcher.installed ? 1.0 : 0.88)
                }
            }
            .frame(width: 44, height: 44)
            .clipShape(.rect(cornerRadius: 10))
            .accessibilityHidden(true)
            .task(id: launcher.clientPath) {
                exeIcon = nil
                if let path = launcher.clientPath {
                    let image = await GameIcon.launcherThumbnail(at: path)
                    if !Task.isCancelled { exeIcon = image }
                }
            }
            VStack(alignment: .leading, spacing: 3) {
                Text(launcher.name).font(.system(size: 15, weight: .medium))
                Text(launcher.installed ? "Windows · Installed in Cellar" : "Windows · Available")
                    .font(.callout).foregroundStyle(.secondary)
            }
            Spacer()
            if let busyLabel {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text(busyLabel)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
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
                    if let onManageStorage {
                        Button("Storage Drives…", systemImage: "externaldrive.badge.plus", action: onManageStorage)
                    }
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
