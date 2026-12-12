import SwiftUI

struct SteamRow: View {
    let paths: [String]
    @State private var confirmingDownload = false
    @Environment(\.openURL) private var openURL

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
                Text(paths.isEmpty ? "Windows · Not detected" : "Windows · Detected")
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if paths.isEmpty {
                Button("Get Steam") { confirmingDownload = true }
                    .buttonStyle(.borderedProminent)
                    .alert("Download Steam for Windows?", isPresented: $confirmingDownload) {
                        Button("Cancel", role: .cancel) {}
                        Button("Download") {
                            openURL(URL(string: "https://cdn.fastly.steamstatic.com/client/installer/SteamSetup.exe")!)
                        }
                    } message: {
                        Text("Your browser will download SteamSetup.exe from Valve. This version of PortCellar can find Steam after manual setup, but can’t install it for you.")
                    }
            } else {
                Button("Show in Finder", systemImage: "folder") {
                    NSWorkspace.shared.activateFileViewerSelecting(paths.map { URL(fileURLWithPath: $0) })
                }
                .labelStyle(.iconOnly).buttonStyle(.borderless).help("Show in Finder")
            }
        }
        .padding(8)
    }
}
