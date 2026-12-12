import SwiftUI

struct LibraryView: View {
    let developer: Bool
    @State private var source: Source = .library
    @State private var folder: URL?
    @State private var result: Discovery?
    @State private var error: String?
    @State private var query = ""
    @State private var refresh = 0
    @FocusState private var searching: Bool

    private var entries: [Discovery.Entry] {
        (result?.entries ?? []).filter {
            query.isEmpty || $0.name.localizedStandardContains(query) ||
                (developer && $0.detail.localizedStandardContains(query))
        }
    }

    private var showSteam: Bool {
        !developer && source == .library &&
            (query.isEmpty || "Steam for Windows".localizedStandardContains(query))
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
                    Text(showSteam ? "Game Stores" : "My Games").font(.headline)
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
        .frame(minWidth: 480, minHeight: 340)
        .task(id: refresh) { await load() }
        .onChange(of: source) { query = ""; refresh += 1 }
    }

    @ViewBuilder private var results: some View {
        if let error {
            ContentUnavailableView("Couldn’t scan", systemImage: "exclamationmark.triangle",
                                   description: Text(developer ? error : "Check that the folder is accessible and try again."))
        } else if result == nil {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if showSteam {
            List {
                if folder != nil { Text("Game Stores").font(.headline).foregroundStyle(.secondary) }
                SteamRow(paths: result?.windowsSteam ?? [])
                if !entries.isEmpty || query.isEmpty {
                    Text("My Games").font(.headline).foregroundStyle(.secondary)
                        .padding(.horizontal, 8).padding(.top, 12)
                        .listRowSeparator(.hidden)
                    if entries.isEmpty {
                        Text("Scan a folder to find your games.").foregroundStyle(.secondary)
                            .padding(8)
                    }
                    ForEach(entries) { EntryRow(entry: $0, developer: false) }
                }
            }
            .listStyle(.inset)
        } else if entries.isEmpty {
            if !query.isEmpty {
                ContentUnavailableView.search(text: query)
            } else {
                ContentUnavailableView("No games found", systemImage: "gamecontroller",
                                       description: Text("Scan a folder containing a Windows game or Steam library."))
            }
        } else {
            List(entries) { EntryRow(entry: $0, developer: developer) }
                .listStyle(.inset)
        }
    }

    private func load() async {
        result = nil
        error = nil
        do {
            var response = try await DiscoveryClient.scan(source)
            guard !Task.isCancelled else { return }
            if !developer, response.entries.contains(where: { $0.kind == .managed }) {
                let profiles = try? await DiscoveryClient.scan(.profiles)
                response.groupGames(profiles: profiles?.entries ?? [])
            }
            if !Task.isCancelled { result = response }
        } catch {
            if !Task.isCancelled { self.error = error.localizedDescription }
        }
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
