import SwiftUI

struct SteamRow: View {
    let paths: [String]
    let managed: Bool
    let action: DiscoveryClient.SteamAction?
    let perform: (DiscoveryClient.SteamAction) -> Void
    @State private var confirmingInstall = false

    var body: some View {
        HStack(spacing: 14) {
            // Use the Mac app only for local artwork. Its presence says nothing about Wine.
            if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.valvesoftware.steam") {
                Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
                    .resizable().frame(width: 52, height: 52).accessibilityHidden(true)
            } else {
                Image(systemName: "gamecontroller.fill").font(.title2).foregroundStyle(.white)
                    .frame(width: 52, height: 52).background(.blue.gradient, in: .rect(cornerRadius: 12))
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 4) {
                Text("Steam").font(.system(size: 16, weight: .medium))
                Text(paths.isEmpty ? "Windows" : "Windows · Detected")
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if action == .install {
                ProgressView().controlSize(.small)
                Text("Installing…").foregroundStyle(.secondary)
            } else if paths.isEmpty {
                Button("Install Steam") { confirmingInstall = true }
                    .buttonStyle(.borderedProminent)
                    .alert("Install Steam for Windows?", isPresented: $confirmingInstall) {
                        Button("Cancel", role: .cancel) {}
                        Button("Install") { perform(.install) }
                    } message: {
                        Text("PortCellar will download and verify Valve’s installer, create a separate Wine environment and run setup. Your Mac Steam library stays separate.")
                    }
            } else {
                if managed {
                    Button(action == .open ? "In use" : "Open") { perform(.open) }
                        .buttonStyle(.borderedProminent).disabled(action != nil)
                }
                Button("Show in Finder", systemImage: "folder") {
                    NSWorkspace.shared.activateFileViewerSelecting(paths.map { URL(fileURLWithPath: $0) })
                }
                .labelStyle(.iconOnly).buttonStyle(.borderless).help("Show in Finder")
            }
        }
        .padding(8)
    }
}
