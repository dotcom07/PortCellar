import SwiftUI

struct LibraryView: View {
    let developer: Bool
    @State private var source: Source = .library
    @State private var folder: URL?
    @State private var result: Discovery?
    @State private var runtimeStatus: RuntimeStatus?
    @State private var compatStats: CompatDbStats?
    @State private var inspectedCompat: CompatFix?
    @State private var error: String?
    @State private var query = ""
    @State private var refresh = 0
    @State private var steamAction: DiscoveryClient.SteamAction?
    @State private var busyLabels: [String: String] = [:]
    @State private var actionError: String?
    @State private var failedLaunchEntry: Discovery.Entry?
    @State private var editingExecutableEntry: Discovery.Entry?
    @State private var showingAddGame = false
    @State private var showingSteamStorage = false
    @State private var availableUpdate: UpdateCheck?
    @State private var updateDismissed = false
    @State private var upToDateNotice: String?
    @AppStorage("hideD3dMetalHint") private var hideD3dMetalHint = false
    @FocusState private var searching: Bool

    private var entries: [Discovery.Entry] {
        (result?.entries ?? []).filter {
            query.isEmpty || $0.name.localizedStandardContains(query) ||
                (developer && $0.detail.localizedStandardContains(query))
        }
    }

    private var launchers: [Discovery.Launcher] {
        (result?.launchers ?? []).filter {
            query.isEmpty || $0.name.localizedStandardContains(query)
        }
    }

    private var showStores: Bool {
        !developer && source == .library &&
            (!launchers.isEmpty || query.isEmpty || "Steam for Windows".localizedStandardContains(query))
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                if developer {
                    Label("Developer Tools", systemImage: "hammer")
                } else {
                    Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 36, height: 36)
                    Text("Cellar")
                }
                Spacer()
                if !developer {
                    Button("Add Game", systemImage: "plus") { showingAddGame = true }
                        .font(.body)
                }
                Button("Scan Folder", systemImage: "folder.badge.plus", action: chooseFolder)
                    .font(.body).keyboardShortcut("o")
                if !developer {
                    SettingsLink { Label("Settings", systemImage: "gearshape") }
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                        .font(.system(size: 16)).foregroundStyle(.secondary).help("Settings (⌘,)")
                }
            }
            .font(.system(size: 21, weight: .semibold, design: .rounded))
            .padding(.horizontal, 20).padding(.bottom, 14)

            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField(developer ? "Search records" : "Search games and stores", text: $query)
                    .textFieldStyle(.plain).focused($searching)
                if !query.isEmpty {
                    Button("Clear search", systemImage: "xmark.circle.fill") { query = "" }
                        .labelStyle(.iconOnly).buttonStyle(.plain).foregroundStyle(.secondary)
                }
            }
            .font(.system(size: 15))
            .padding(11)
            .background(.quaternary.opacity(0.6), in: .rect(cornerRadius: 11))
            .padding(.horizontal, 20)
            .background(Button("Search") { searching = true }.keyboardShortcut("f").hidden())

            if !developer, let update = availableUpdate, update.updateAvailable, !updateDismissed {
                HStack(spacing: 10) {
                    Image(systemName: "arrow.down.circle.fill").foregroundStyle(.blue)
                    Text("PortCellar \(update.latestTag) is available (current: v\(update.currentVersion)).")
                        .font(.callout)
                    Spacer()
                    if busyLabels["app-update"] != nil {
                        ProgressView().controlSize(.small)
                    } else if update.inPlaceSupported {
                        Button("Update Now") { installAppUpdate() }
                            .buttonStyle(.borderedProminent)
                            .controlSize(.small)
                    } else if let url = URL(string: update.releaseUrl) {
                        Link("View Release ↗", destination: url).font(.callout)
                    }
                    Button("Dismiss", systemImage: "xmark") { updateDismissed = true }
                        .labelStyle(.iconOnly).buttonStyle(.borderless).foregroundStyle(.secondary)
                }
                .padding(10)
                .background(.blue.opacity(0.08), in: .rect(cornerRadius: 10))
                .padding(.horizontal, 20).padding(.top, 10)
            }

            if !developer, runtimeStatus?.runtimeUpdateAvailable == true {
                HStack(spacing: 10) {
                    Image(systemName: "arrow.triangle.2.circlepath.circle.fill").foregroundStyle(.blue)
                    Text("A newer verified Cellar Wine runtime is ready for this version.")
                        .font(.callout)
                    Spacer()
                    if busyLabels["setup-runtime"] != nil {
                        ProgressView().controlSize(.small)
                    } else {
                        Button("Update Runtime") {
                            runTask(id: "setup-runtime", label: "Updating…") { try await DiscoveryClient.setupRuntime() }
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                    }
                }
                .padding(10)
                .background(.blue.opacity(0.08), in: .rect(cornerRadius: 10))
                .padding(.horizontal, 20).padding(.top, 10)
            }

            if developer, let runtimeStatus {
                HStack(spacing: 12) {
                    Label("\(runtimeStatus.bundles.count) runtime bundle(s)", systemImage: "cpu")
                    if runtimeStatus.graphics?.dxvkRoot != nil {
                        Label("DXVK", systemImage: "checkmark.circle")
                            .foregroundStyle(.green)
                    }
                    if runtimeStatus.graphics?.dxmtRoot != nil {
                        Label("DXMT", systemImage: "checkmark.circle")
                            .foregroundStyle(.green)
                    }
                    if runtimeStatus.localD3dmetal != nil {
                        Label("D3DMetal bound", systemImage: "checkmark.seal")
                            .foregroundStyle(.green)
                    }
                    if let compatStats {
                        Label("\(compatStats.totalEntries) compat fixes", systemImage: "books.vertical")
                    }
                    Spacer()
                    Text(runtimeStatus.cellarRoot).lineLimit(1).truncationMode(.middle)
                }
                .font(.caption).foregroundStyle(.secondary)
                .padding(.horizontal, 24).padding(.top, 10)
            } else if let runtimeStatus, !runtimeStatus.isRuntimeReady {
                let needsWine = !runtimeStatus.hasRuntimeBundle
                HStack(spacing: 10) {
                    Image(systemName: "wand.and.stars").foregroundStyle(.blue)
                    Text(needsWine
                         ? "Install the open-source Cellar runtime (Wine, MoltenVK, GStreamer, Mono, Gecko, DXVK & DXMT) — no separate Wine install needed."
                         : "Install open-source graphics layers (DXVK & DXMT) so Windows stores and games can render smoothly.")
                        .font(.callout)
                    Spacer()
                    if busyLabels["setup-runtime"] != nil {
                        ProgressView().controlSize(.small)
                    } else {
                        Button(needsWine ? "Install Runtime" : "Install Graphics") {
                            runTask(id: "setup-runtime", label: "Installing…") {
                                if needsWine {
                                    try await DiscoveryClient.setupRuntime()
                                } else {
                                    try await DiscoveryClient.setupGraphics()
                                }
                            }
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                    }
                }
                .padding(10)
                .background(.blue.opacity(0.08), in: .rect(cornerRadius: 10))
                .padding(.horizontal, 20).padding(.top, 10)
            } else if let runtimeStatus, runtimeStatus.localD3dmetal == nil, !hideD3dMetalHint {
                HStack(spacing: 8) {
                    Image(systemName: "sparkles").foregroundStyle(.secondary)
                    Text("Optional: some DirectX 11/12 games may run better with Apple D3DMetal from Game Porting Toolkit, downloaded separately.")
                        .font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    SettingsLink { Text("Set Up…") }.controlSize(.small)
                    Button("Dismiss", systemImage: "xmark") { hideD3dMetalHint = true }
                        .labelStyle(.iconOnly).buttonStyle(.borderless).foregroundStyle(.secondary)
                }
                .padding(.horizontal, 24).padding(.top, 10)
            }

            HStack {
                if developer || folder != nil {
                    Picker("Source", selection: $source) {
                        Text(developer ? "Installations" : "Library").tag(Source.library)
                        if developer { Text("Profiles").tag(Source.profiles) }
                        if let folder { Text("Folder").tag(Source.folder(folder)) }
                    }
                    .labelsHidden().pickerStyle(.segmented).fixedSize()
                    if case .folder(let url) = source {
                        Text(url.lastPathComponent).lineLimit(1).truncationMode(.middle)
                    }
                } else {
                    Text(showStores ? "Game Stores" : "My Games").font(.headline)
                }
                Spacer()
                if let result, result.truncated || result.skipped > 0 {
                    Text(result.truncated ? "Partial scan" : "\(result.skipped) skipped")
                        .foregroundStyle(.orange)
                }
                Button("Refresh", systemImage: "arrow.clockwise") { refresh += 1 }
                    .buttonStyle(.borderless).labelStyle(.iconOnly).keyboardShortcut("r")
                    .help("Refresh (⌘R)")
            }
            .foregroundStyle(.secondary)
            .padding(.horizontal, 24).padding(.top, 18).padding(.bottom, 6)
            results
        }
        .frame(minWidth: 520, minHeight: 360)
        .sheet(isPresented: $showingAddGame) {
            AddGameSheet(runtimeStatus: runtimeStatus) { refresh += 1 }
        }
        .sheet(isPresented: $showingSteamStorage) {
            SteamStorageSheet { refresh += 1 }
        }
        .sheet(item: $editingExecutableEntry) { entry in
            ChangeExecutableSheet(entry: entry) { launchAfterSave in
                refresh += 1
                if launchAfterSave {
                    runManagedLaunch(for: entry)
                }
            }
        }
        .sheet(item: $inspectedCompat) { fix in
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(fix.title).font(.title2.bold())
                    Text("\(fix.store.uppercased()) #\(fix.storeId) · Sources: \(fix.sources.joined(separator: ", "))")
                        .font(.caption).foregroundStyle(.secondary)

                    if let warning = fix.anticheatWarning {
                        HStack(spacing: 8) {
                            Image(systemName: "exclamationmark.shield.fill").foregroundStyle(.red)
                            Text(warning).font(.callout)
                        }
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.red.opacity(0.1), in: .rect(cornerRadius: 8))
                    }

                    if let decision = fix.backendDecision {
                        VStack(alignment: .leading, spacing: 4) {
                            Label("Auto Backend: \(decision.backend.uppercased()) (\(decision.evidenceTier))", systemImage: "cpu")
                                .font(.headline)
                            Text(decision.reason).font(.callout).foregroundStyle(.secondary)
                        }
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.blue.opacity(0.08), in: .rect(cornerRadius: 8))
                    }

                    if let mac = fix.portcellarMacos {
                        GroupBox("PortCellar macOS (Priority)") {
                            VStack(alignment: .leading, spacing: 6) {
                                if let mod = mac.moduleId {
                                    Label("First-party module: modules/\(mod)", systemImage: "checkmark.seal")
                                }
                                if let b = mac.recommendedBackend {
                                    Label("Preferred macOS backend: \(b)", systemImage: "display")
                                }
                                if let note = mac.notes {
                                    Text(note).font(.callout).foregroundStyle(.secondary)
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }

                    GroupBox("External Reference (not verified macOS playability)") {
                        VStack(alignment: .leading, spacing: 6) {
                            if let pcgw = fix.externalReference?.pcgamingwiki {
                                if !pcgw.graphicsApis.isEmpty {
                                    Label("Graphics APIs: \(pcgw.graphicsApis.joined(separator: ", "))", systemImage: "cube")
                                }
                                if !pcgw.engines.isEmpty {
                                    Label("Engine: \(pcgw.engines.joined(separator: ", "))", systemImage: "gearshape.2")
                                }
                                if !pcgw.savePaths.isEmpty {
                                    Text("Saves: \(pcgw.savePaths.joined(separator: " · "))")
                                        .font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
                                }
                                if !pcgw.configPaths.isEmpty {
                                    Text("Config: \(pcgw.configPaths.joined(separator: " · "))")
                                        .font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
                                }
                                if let url = URL(string: pcgw.pageUrl) {
                                    Link("PCGamingWiki page ↗", destination: url).font(.caption)
                                }
                            }
                            if let pdb = fix.externalReference?.protondb {
                                Label("ProtonDB (Linux/Proton only): \(pdb.tier.capitalized) · \(pdb.totalReports) reports (\(pdb.confidence))", systemImage: "gauge.medium")
                                    .font(.callout)
                                if let url = URL(string: pdb.url) {
                                    Link("ProtonDB reports ↗", destination: url).font(.caption)
                                }
                            }
                            if !fix.dependencies.isEmpty {
                                Label("Native dependencies: \(fix.dependencies.joined(separator: ", "))", systemImage: "shippingbox")
                            }
                            if !fix.unmappedVerbs.isEmpty {
                                Label("Winetricks verbs (opt-in): \(fix.unmappedVerbs.joined(separator: ", "))", systemImage: "wrench")
                                    .font(.callout).foregroundStyle(.secondary)
                            }
                            if !fix.dllOverrides.isEmpty {
                                let ov = fix.dllOverrides.map { "\($0.key)=\($0.value)" }.sorted().joined(separator: ";")
                                Label("DLL overrides: \(ov)", systemImage: "wrench.and.screwdriver")
                            }
                            if let urlStr = fix.sourceUrl, let url = URL(string: urlStr) {
                                Link("Inspect umu-protonfixes source on GitHub ↗", destination: url)
                                    .font(.caption)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }

                    HStack {
                        Spacer()
                        Button("Done") { inspectedCompat = nil }
                            .keyboardShortcut(.defaultAction)
                    }
                }
                .padding(20)
            }
            .frame(minWidth: 500, maxWidth: 540, minHeight: 340, maxHeight: 540)
        }
        .alert("Cellar couldn’t complete the request", isPresented: Binding(
            get: { actionError != nil }, set: { if !$0 { actionError = nil; failedLaunchEntry = nil } }
        )) {
            if let failed = failedLaunchEntry {
                Button("Change Executable…") {
                    actionError = nil
                    failedLaunchEntry = nil
                    editingExecutableEntry = failed
                }
            }
            Button("OK", role: .cancel) {}
        } message: {
            Text(actionError ?? "")
        }
        .alert("Updates", isPresented: Binding(
            get: { upToDateNotice != nil }, set: { if !$0 { upToDateNotice = nil } }
        )) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(upToDateNotice ?? "")
        }
        .task(id: refresh) { await load() }
        .task {
            if !developer {
                availableUpdate = try? await DiscoveryClient.checkUpdate()
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: .portcellarCheckForUpdates)) { _ in
            guard !developer else { return }
            checkForUpdatesManually()
        }
        .onChange(of: source) { result = nil; query = ""; refresh += 1 }
    }

    @ViewBuilder private var results: some View {
        if let error {
            ContentUnavailableView("Couldn’t scan", systemImage: "exclamationmark.triangle",
                                   description: Text(developer ? error : "Check that the folder is accessible and try again."))
        } else if result == nil {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if showStores {
            List {
                if folder != nil { Text("Game Stores").font(.headline).foregroundStyle(.secondary) }
                if !launchers.isEmpty {
                    ForEach(launchers) { launcher in
                        StoreRow(
                            launcher: launcher,
                            busyLabel: busyLabels["store:\(launcher.id)"],
                            onManageStorage: launcher.id == "steam" ? { showingSteamStorage = true } : nil
                        ) { action in
                            runLauncher(launcher.id, action: action)
                        }
                    }
                } else {
                    SteamRow(paths: result?.windowsSteam ?? [], managed: result?.managedSteam == true,
                             action: steamAction, perform: runSteam)
                }
                if !entries.isEmpty || query.isEmpty {
                    Text("My Games").font(.headline).foregroundStyle(.secondary)
                        .padding(.horizontal, 8).padding(.top, 12)
                        .listRowSeparator(.hidden)
                    if entries.isEmpty {
                        Text("Add a Windows game, install a store above, or scan a folder.")
                            .foregroundStyle(.secondary)
                            .padding(8)
                    }
                    ForEach(entries) { entry in
                        entryRow(for: entry)
                    }
                }
            }
            .listStyle(.inset)
        } else if entries.isEmpty {
            if !query.isEmpty {
                ContentUnavailableView.search(text: query)
            } else {
                ContentUnavailableView("No games found", systemImage: "gamecontroller",
                                       description: Text("Add a Windows game or scan a folder containing a Windows game or Steam library."))
            }
        } else {
            List(entries) { entry in
                entryRow(for: entry)
            }
            .listStyle(.inset)
        }
    }

    private func installAppUpdate() {
        runTask(id: "app-update", label: "Updating…") {
            let staged = try await DiscoveryClient.stageUpdate()
            DiscoveryClient.installStagedUpdateAndRelaunch(staged)
            await MainActor.run { NSApp.terminate(nil) }
        }
    }

    private func checkForUpdatesManually() {
        Task {
            do {
                let check = try await DiscoveryClient.checkUpdate()
                availableUpdate = check
                updateDismissed = false
                if !check.updateAvailable {
                    upToDateNotice = "PortCellar v\(check.currentVersion) is up to date (latest: \(check.latestTag))."
                }
            } catch {
                actionError = error.localizedDescription
            }
        }
    }

    private func entryRow(for entry: Discovery.Entry) -> EntryRow {
        let playAction: (() -> Void)? = if entry.kind == .managed {
            { runManagedLaunch(for: entry) }
        } else if let appId = entry.steamAppId {
            { runTask(id: entry.id, label: "Launching…") { try await DiscoveryClient.launchSteamGame(appId: appId) } }
        } else {
            nil
        }
        let changeExeAction: (() -> Void)? = entry.kind == .managed ? {
            editingExecutableEntry = entry
        } : nil
        let backendAction: ((String) -> Void)? = if entry.kind == .managed {
            { backend in
                runTask(id: entry.id, label: "Updating…") {
                    try await DiscoveryClient.setBackend(root: entry.path, backend: backend)
                }
            }
        } else if let appId = entry.steamAppId {
            { backend in
                runTask(id: entry.id, label: "Updating…") {
                    try await DiscoveryClient.setSteamBackend(appId: appId, backend: backend)
                }
            }
        } else {
            nil
        }
        let deleteAction: ((Bool) -> Void)? = entry.kind == .managed ? { backup in
            runTask(id: entry.id, label: "Deleting…") {
                try await DiscoveryClient.deleteManaged(root: entry.path, backupSaves: backup)
            }
        } : nil
        let compatAction: (() -> Void)? = if let appId = entry.steamAppId {
            { inspectCompat(store: "steam", id: appId) }
        } else if let gogId = entry.gogGameId {
            { inspectCompat(store: "gog", id: gogId) }
        } else {
            nil
        }
        return EntryRow(
            entry: entry,
            developer: developer,
            busyLabel: busyLabels[entry.id],
            onPlay: playAction,
            onInspectCompat: compatAction,
            onChangeBackend: backendAction,
            onChangeExecutable: changeExeAction,
            onDelete: deleteAction
        )
    }

    private func runManagedLaunch(for entry: Discovery.Entry) {
        guard busyLabels[entry.id] == nil, busyLabels["app-update"] == nil else { return }
        busyLabels[entry.id] = "Running…"
        Task {
            defer {
                busyLabels.removeValue(forKey: entry.id)
                refresh += 1
            }
            do {
                try await DiscoveryClient.launchManaged(root: entry.path)
            } catch {
                failedLaunchEntry = entry
                actionError = error.localizedDescription
            }
        }
    }

    private func runSteam(_ action: DiscoveryClient.SteamAction) {
        guard steamAction == nil else { return }
        steamAction = action
        Task {
            defer { steamAction = nil }
            do {
                try await DiscoveryClient.steam(action)
                refresh += 1
            } catch {
                actionError = error.localizedDescription
            }
        }
    }

    private func runLauncher(_ id: String, action: DiscoveryClient.LauncherAction) {
        let label: String = switch action {
        case .install: "Installing…"
        case .open: "Running…"
        case .delete: "Deleting…"
        }
        runTask(id: "store:\(id)", label: label) {
            try await DiscoveryClient.launcher(id, action: action)
        }
    }

    private func runTask(id: String, label: String = "Working…", work: @escaping () async throws -> Void) {
        guard busyLabels[id] == nil, busyLabels["app-update"] == nil else { return }
        busyLabels[id] = label
        Task {
            defer {
                busyLabels.removeValue(forKey: id)
                refresh += 1
            }
            do {
                try await work()
            } catch {
                actionError = error.localizedDescription
            }
        }
    }

    private func inspectCompat(store: String, id: String) {
        Task {
            do {
                if let fix = try await DiscoveryClient.compatLookup(store: store, id: id) {
                    inspectedCompat = fix
                } else {
                    actionError = "No community compatibility entry found for \(store.uppercased()) #\(id). Standard Cellar defaults apply."
                }
            } catch {
                actionError = error.localizedDescription
            }
        }
    }

    private func load() async {
        error = nil
        // Games on another drive can wait on macOS asking for access to it; show the rest first.
        if source == .library, result == nil, let local = try? await DiscoveryClient.scan(.library, skipLinked: true) {
            let grouped = await grouped(local)
            let rt = try? await DiscoveryClient.runtimes()
            let cs = try? await DiscoveryClient.compatStats()
            guard !Task.isCancelled else { return }
            result = grouped
            runtimeStatus = rt
            compatStats = cs
        }
        do {
            let response = await grouped(try await DiscoveryClient.scan(source))
            guard !Task.isCancelled else { return }
            let rt = try? await DiscoveryClient.runtimes()
            let cs = try? await DiscoveryClient.compatStats()
            if !Task.isCancelled {
                result = response
                runtimeStatus = rt
                compatStats = cs
            }
        } catch {
            if !Task.isCancelled { self.error = error.localizedDescription }
        }
    }

    private func grouped(_ response: Discovery) async -> Discovery {
        var response = response
        if !developer, response.entries.contains(where: { $0.kind == .managed }) {
            let profiles = try? await DiscoveryClient.scan(.profiles)
            response.groupGames(profiles: profiles?.entries ?? [])
        }
        return response
    }

    private func chooseFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.prompt = "Scan"
        if panel.runModal() == .OK, let url = panel.url {
            folder = url
            if source == .folder(url) { refresh += 1 }
            else { source = .folder(url) }
        }
    }
}
