import SwiftUI
import UniformTypeIdentifiers

/// Settings → Runtime → Graphics Backends.
struct GraphicsBackendsView: View {
    @State private var status: RuntimeStatus?
    @State private var detected: [RuntimeStatus.LocalD3dMetal] = []
    @State private var licenseAccepted = false
    @State private var keepSavesOnUninstall = true
    @State private var uninstallPlan: UninstallPlan?
    @State private var confirmUninstall = false
    @State private var updateCheck: UpdateCheck?
    @State private var confirmAppUpdate = false
    @State private var busy = false
    @State private var error: String?
    @State private var refresh = 0

    private static let gptkPage = URL(string: "https://developer.apple.com/games/game-porting-toolkit/")!
    private static let downloadsPage = URL(string: "https://developer.apple.com/download/all/?q=game%20porting%20toolkit")!

    var body: some View {
        Form {
            Section("App Updates") {
                LabeledContent("Current version", value: currentAppVersion)
                if let check = updateCheck {
                    LabeledContent("Latest release") {
                        if check.updateAvailable {
                            Label("\(check.latestTag) available", systemImage: "arrow.down.circle.fill")
                                .foregroundStyle(.blue)
                        } else {
                            Label("Up to date (\(check.latestTag))", systemImage: "checkmark.circle")
                                .foregroundStyle(.green)
                        }
                    }
                    LabeledContent("Package variant", value: check.variant == "all-in-one" ? "All-in-One" : "Lite")
                }
                HStack {
                    Button("Check for Updates") {
                        perform { updateCheck = try await DiscoveryClient.checkUpdate() }
                    }
                    if let check = updateCheck, check.updateAvailable {
                        if check.inPlaceSupported {
                            Button("Download & Install \(check.latestTag)") {
                                confirmAppUpdate = true
                            }
                            .buttonStyle(.borderedProminent)
                        }
                        if let url = URL(string: check.releaseUrl) {
                            Link("Release Notes ↗", destination: url)
                        }
                    }
                    Spacer()
                }
                .disabled(busy)
                Text("Updates verify SHA256SUMS.txt, bundle identifier, and code signature before replacing PortCellar.app. Your game prefixes and saves stay intact.")
                    .font(.caption).foregroundStyle(.secondary)
            }

            Section("Open-Source Graphics Backends") {
                row("DXMT (Direct3D 10/11 → Metal)", ready: hasDXMT)
                row("DXVK (Direct3D 9/10/11 → Vulkan → MoltenVK)", ready: hasDXVK)
                row("vkd3d (Direct3D 12 → Vulkan → MoltenVK)", ready: hasVkd3d)
                row("WineD3D (Direct3D → OpenGL, built into Wine)", ready: status?.hasRuntimeBundle == true)
                if status?.runtimeUpdateAvailable == true {
                    HStack {
                        Label("A newer verified Cellar Wine runtime is available for this app version.", systemImage: "arrow.triangle.2.circlepath")
                            .font(.callout).foregroundStyle(.blue)
                        Spacer()
                        Button("Update Runtime") {
                            perform { try await DiscoveryClient.setupRuntime() }
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(busy)
                    }
                }
                Text("Included with the Cellar runtime. These work without anything from Apple.")
                    .font(.caption).foregroundStyle(.secondary)
            }

            Section("Apple D3DMetal (Optional)") {
                Text("D3DMetal is Apple's Direct3D 11/12 → Metal translator from the Game Porting Toolkit (GPTK). It may improve compatibility for some DirectX 11/12 games. It is not guaranteed to help, and PortCellar does not include it: you download it from Apple and link your own copy.")
                    .font(.callout)
                HStack {
                    Link("Game Porting Toolkit ↗", destination: Self.gptkPage)
                    Link("Apple Developer downloads ↗", destination: Self.downloadsPage)
                }
                .font(.callout)
                Text("Download Apple's Game Porting Toolkit DMG, turn on the license toggle below, then click Import DMG or Folder…. Cellar copies redist/lib into \(d3dmetalFolder)/<version> automatically.")
                    .font(.caption).foregroundStyle(.secondary).textSelection(.enabled)

                if let linked = status?.localD3dmetal {
                    LabeledContent("Linked") {
                        Text(linked.path).lineLimit(1).truncationMode(.middle).textSelection(.enabled)
                    }
                    LabeledContent("Version", value: linked.version ?? "Unknown")
                    if linked.appleSigned == true {
                        LabeledContent("Signature") {
                            Label("Apple cryptographic signature verified", systemImage: "checkmark.shield.fill")
                                .foregroundStyle(.green)
                        }
                    }
                    if linked.hasMetalfxBridge == true {
                        LabeledContent("MetalFX / DLSS") {
                            Label("MetalFX NGX bridge ready", systemImage: "sparkles")
                                .foregroundStyle(.blue)
                        }
                    }
                    LabeledContent("PortCellar support") {
                        if status?.d3dmetalRelease?.renderingVerified == true {
                            Label("Rendering verified", systemImage: "checkmark.seal").foregroundStyle(.green)
                        } else {
                            Label("Unverified — per-game opt-in only", systemImage: "exclamationmark.triangle")
                                .foregroundStyle(.orange)
                        }
                    }
                    if let note = status?.d3dmetalRelease?.note {
                        Text(note).font(.caption).foregroundStyle(.secondary)
                    }
                } else {
                    LabeledContent("Linked", value: "Not linked")
                }
            }

            Section("Apple License") {
                Text("Apple licenses the Game Porting Toolkit, including D3DMetal, separately from PortCellar. Its terms limit use to developing, testing and evaluating games for Apple platforms and restrict redistribution. Read the License.pdf included in your download; it is the authority, not this summary.")
                    .font(.callout)
                Toggle("I have read Apple's license for my Game Porting Toolkit copy and will use it within its terms.",
                       isOn: $licenseAccepted)
            }

            Section("Link") {
                ForEach(detected, id: \.self) { candidate in
                    HStack {
                        VStack(alignment: .leading) {
                            Text(candidate.version.map { "D3DMetal \($0)" } ?? "D3DMetal (unknown version)")
                            Text(candidate.path).font(.caption).foregroundStyle(.secondary)
                                .lineLimit(1).truncationMode(.middle)
                        }
                        Spacer()
                        if candidate.path == status?.localD3dmetal?.path {
                            Text("Linked").foregroundStyle(.secondary)
                        } else {
                            Button("Link") { link(candidate.path) }.disabled(!licenseAccepted || busy)
                        }
                    }
                }
                HStack {
                    Button("Detect") { perform { detected = try await DiscoveryClient.detectD3dMetal() } }
                    Button("Import DMG or Folder…", action: chooseSource).disabled(!licenseAccepted)
                    Spacer()
                    if let previous = status?.previousD3dmetal {
                        Button("Roll Back to \(previous.version ?? "Previous")") {
                            perform { try await DiscoveryClient.rollbackD3dMetal() }
                        }
                    }
                    if status?.localD3dmetal != nil {
                        Button("Unlink", role: .destructive) {
                            perform { try await DiscoveryClient.unlinkD3dMetal() }
                        }
                    }
                }
                .disabled(busy)
                Text("Choose a backend per game from its ⋯ menu: Auto, DXVK, DXMT, D3DMetal or WineD3D. Auto only selects D3DMetal versions PortCellar has rendering-verified. Unlinking leaves Apple's files untouched.")
                    .font(.caption).foregroundStyle(.secondary)
            }

            Section("Uninstall & Clean Up") {
                Text("Remove PortCellar.app along with its runtimes, Wine prefixes, launcher stores, and macOS caches, preferences, and saved state.")
                    .font(.callout)
                Toggle("Keep game save backups (\(d3dmetalFolder.replacingOccurrences(of: "/d3dmetal", with: "/saves")))",
                       isOn: $keepSavesOnUninstall)
                if let plan = uninstallPlan {
                    Text("\(plan.targets.count) paths (\(formattedBytes(plan.totalBytes))) will be removed.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                HStack {
                    Button("Inspect Data") {
                        perform {
                            uninstallPlan = try await DiscoveryClient.planUninstall(
                                keepSaves: keepSavesOnUninstall,
                                removeApp: isRunningAppBundle
                            )
                        }
                    }
                    Spacer()
                    Button("Uninstall Cellar…", role: .destructive) {
                        perform {
                            uninstallPlan = try await DiscoveryClient.planUninstall(
                                keepSaves: keepSavesOnUninstall,
                                removeApp: isRunningAppBundle
                            )
                            confirmUninstall = true
                        }
                    }
                }
                .disabled(busy)
            }
        }
        .formStyle(.grouped)
        .confirmationDialog(
            "Uninstall Cellar and remove all local data?",
            isPresented: $confirmUninstall,
            titleVisibility: .visible
        ) {
            Button(keepSavesOnUninstall ? "Uninstall (Keep Saves)" : "Uninstall Everything", role: .destructive) {
                runCleanUninstall()
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            if let plan = uninstallPlan {
                Text("This will stop running Wine sessions and permanently remove \(plan.targets.count) paths (\(formattedBytes(plan.totalBytes))), including PortCellar's copies of your games, macOS caches and preferences." + (keepSavesOnUninstall ? " Save backups in saves/ will be preserved." : " Save backups will also be deleted."))
            }
        }
        .confirmationDialog(
            "Install PortCellar \(updateCheck?.latestTag ?? "")?",
            isPresented: $confirmAppUpdate,
            titleVisibility: .visible
        ) {
            Button("Download, Verify & Relaunch") { runAppUpdate() }
            Button("Cancel", role: .cancel) {}
        } message: {
            if let check = updateCheck {
                Text("Cellar will download \(check.assetName), verify its SHA-256 checksum and code signature, replace PortCellar.app, and relaunch automatically.")
            }
        }
        .alert("PortCellar", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(error ?? "")
        }
        .task(id: refresh) { status = try? await DiscoveryClient.runtimes() }
    }

    private var hasDXMT: Bool {
        status?.graphics?.dxmtRoot != nil || status?.bundles.contains { $0.dxmtRoot != nil } == true
    }

    private var hasDXVK: Bool {
        status?.graphics?.dxvkRoot != nil || status?.bundles.contains { $0.dxvkRoot != nil } == true
    }

    private var hasVkd3d: Bool {
        status?.bundles.contains { $0.hasVkd3d == true } == true
    }

    private var d3dmetalFolder: String {
        status.map { "\($0.cellarRoot)/d3dmetal" } ?? "<Cellar>/d3dmetal"
    }

    private func row(_ title: String, ready: Bool) -> some View {
        LabeledContent(title) {
            Label(ready ? "Installed" : "Not installed", systemImage: ready ? "checkmark.circle" : "circle.dashed")
                .foregroundStyle(ready ? .green : .secondary)
        }
    }

    private func link(_ path: String) {
        perform { try await DiscoveryClient.importD3dMetal(path: path) }
    }

    private func perform(_ work: @escaping () async throws -> Void) {
        busy = true
        Task {
            defer { busy = false; refresh += 1 }
            do { try await work() } catch { self.error = error.localizedDescription }
        }
    }

    private var currentAppVersion: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "dev"
    }

    private func runAppUpdate() {
        perform {
            let staged = try await DiscoveryClient.stageUpdate()
            DiscoveryClient.installStagedUpdateAndRelaunch(staged)
            await MainActor.run { NSApp.terminate(nil) }
        }
    }

    private var isRunningAppBundle: Bool {
        Bundle.main.bundleURL.pathExtension == "app"
            && Bundle.main.bundleIdentifier == "org.portcellar.PortCellar"
    }

    private func formattedBytes(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(min(bytes, UInt64(Int64.max))), countStyle: .file)
    }

    private func runCleanUninstall() {
        perform {
            try await DiscoveryClient.executeUninstall(keepSaves: keepSavesOnUninstall)
            uninstallPlan = nil
            if isRunningAppBundle {
                scheduleAppSelfRemoval(appURL: Bundle.main.bundleURL)
                await MainActor.run { NSApp.terminate(nil) }
            }
        }
    }

    private func scheduleAppSelfRemoval(appURL: URL) {
        let pid = ProcessInfo.processInfo.processIdentifier
        let script = """
        while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
        if [ "$(defaults read "$2/Contents/Info" CFBundleIdentifier 2>/dev/null)" = "org.portcellar.PortCellar" ]; then
          rm -rf "$2"
        fi
        """
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/bin/sh")
        proc.arguments = ["-c", script, "--", String(pid), appURL.path]
        proc.standardInput = FileHandle.nullDevice
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = FileHandle.nullDevice
        try? proc.run()
    }

    private func chooseSource() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowedContentTypes = [.diskImage, .folder]
        panel.message = "Choose Apple's Game Porting Toolkit .dmg file or a redist/lib folder. Cellar will copy redist/lib into \(d3dmetalFolder)/<version>."
        if panel.runModal() == .OK, let url = panel.url { link(url.path) }
    }
}
