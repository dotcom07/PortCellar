import SwiftUI

struct AddGameSheet: View {
    let runtimeStatus: RuntimeStatus?
    let onCreated: () -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var name = ""
    @State private var sourceURL: URL?
    @State private var storageURL: URL?
    @State private var copyCost: CopyCost?
    @State private var movesSource = false
    @State private var executablePath = ""
    @State private var candidates: [ExecutableCandidate] = []
    @State private var scanningExecutables = false
    @State private var backend = "auto"
    @State private var busy = false
    @State private var error: String?

    private let backends = [
        ("auto", "Auto (Recommended)"),
        ("wined3d", "WineD3D (Built-in)"),
        ("dxmt", "DXMT (Metal)"),
        ("dxvk", "DXVK (Vulkan)"),
        ("d3dmetal", "D3DMetal (Local GPTK)"),
    ]

    private var slug: String {
        let lower = name.lowercased()
        let parts = lower.split { !($0.isASCII && ($0.isLetter || $0.isNumber)) }
        let joined = parts.joined(separator: "-")
        return joined.isEmpty ? "game" : String(joined.prefix(40))
    }

    /// Space the container's copy of the game needs beyond the original.
    enum CopyCost: Equatable {
        case shared
        case full(game: Int64, free: Int64, canMove: Bool)

        /// Room for the Wine prefix, about 450 MB when new.
        static let prefix: Int64 = 500_000_000

        var canMove: Bool {
            if case .full(_, _, let canMove) = self { return canMove }
            return false
        }

        func fits(moving: Bool) -> Bool {
            guard case .full(let game, let free, _) = self else { return true }
            return Self.prefix + (moving ? 0 : game) <= free
        }

        func message(moving: Bool) -> String {
            guard case .full(let game, let free, _) = self else {
                return "This drive shares data between the original and the copy, so the copy takes almost no extra space."
            }
            let needed = Self.prefix + (moving ? 0 : game)
            var text = "Needs \(needed.formatted(.byteCount(style: .file))) more here; \(free.formatted(.byteCount(style: .file))) is free."
            if moving {
                text += " The folder moves when you first play. Games can change its files. Deleting the game from Cellar puts the folder back."
            }
            if !fits(moving: moving) {
                text += canMove && !moving && fits(moving: true)
                    ? " Choose Move, free up space or use another drive."
                    : " Free up space or use another drive."
            }
            return text
        }
    }

    /// The copy is free only when one volume that supports cloning holds both folders.
    nonisolated static func copyCost(from source: URL, to storage: URL) -> CopyCost? {
        let keys: Set<URLResourceKey> = [.volumeURLKey, .volumeSupportsFileCloningKey, .volumeAvailableCapacityKey]
        guard let target = try? existingAncestor(of: storage).resourceValues(forKeys: keys),
              let origin = try? source.resourceValues(forKeys: [.volumeURLKey]) else { return nil }
        let sameVolume = target.volume == origin.volume
        if target.volumeSupportsFileCloning == true, sameVolume { return .shared }
        guard let free = target.volumeAvailableCapacity,
              let files = FileManager.default.enumerator(at: source, includingPropertiesForKeys: [.fileSizeKey]) else { return nil }
        var game: Int64 = 0
        for case let file as URL in files {
            game += Int64((try? file.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0)
        }
        return .full(game: game, free: Int64(free), canMove: sameVolume)
    }

    nonisolated private static func existingAncestor(of url: URL) -> URL {
        var existing = url
        while !FileManager.default.fileExists(atPath: existing.path), existing.path != "/" {
            existing.deleteLastPathComponent()
        }
        return existing
    }

    private var moving: Bool { movesSource && copyCost?.canMove == true }

    private var defaultStorage: URL {
        let cellarRoot = runtimeStatus?.cellarRoot ?? (FileManager.default.currentDirectoryPath + "/.portcellar")
        return URL(fileURLWithPath: cellarRoot).appendingPathComponent("installations")
    }

    /// Prefer the drive that already holds the game, so a large game does not fill the Cellar's drive.
    static func suggestedStorage(for source: URL, default fallback: URL) -> URL {
        let keys: Set<URLResourceKey> = [.volumeURLKey, .volumeIsReadOnlyKey, .volumeIsLocalKey]
        guard let values = try? source.resourceValues(forKeys: keys),
              let volume = values.volume, values.volumeIsReadOnly == false, values.volumeIsLocal == true,
              volume.standardizedFileURL != source.standardizedFileURL else { return fallback }
        guard let cellarVolume = try? existingAncestor(of: fallback).resourceValues(forKeys: [.volumeURLKey]).volume,
              cellarVolume != volume else { return fallback }
        return volume.appendingPathComponent("PortCellar")
    }

    private var resolvedWine: String? {
        if let bundle = runtimeStatus?.bundles.first {
            return bundle.wine
        }
        let standard = "/Applications/Wine Stable.app/Contents/Resources/wine/bin/wine"
        return FileManager.default.isExecutableFile(atPath: standard) ? standard : nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Add Windows Game to Cellar")
                .font(.title2.bold())
            Text("Create an isolated Cellar container for any standalone or GOG game folder." + (moving ? "" : " Original files stay untouched."))
                .font(.callout).foregroundStyle(.secondary)

            Form {
                TextField("Game Name", text: $name)
                HStack {
                    TextField("Game Folder", text: Binding(
                        get: { sourceURL?.path ?? "" },
                        set: { _ in }
                    ))
                    .disabled(true)
                    Button("Choose Folder…", action: pickFolder)
                }
                HStack {
                    TextField("Store In", text: Binding(
                        get: { (storageURL ?? defaultStorage).path },
                        set: { _ in }
                    ))
                    .disabled(true)
                    Button("Change…", action: pickStorage)
                }
                if copyCost?.canMove == true {
                    Picker("Game Files", selection: $movesSource) {
                        Text("Copy (keep the original)").tag(false)
                        Text("Move (no second copy)").tag(true)
                    }
                }
                Section {
                    ExecutablePickerSection(
                        baseDirectory: sourceURL,
                        candidates: candidates,
                        scanning: scanningExecutables,
                        selectedPath: $executablePath
                    )
                } header: {
                    Text(candidates.count > 1 ? "Launch Executable (choose one — you can change this later)" : "Launch Executable")
                }
                Picker("Graphics Backend", selection: $backend) {
                    ForEach(backends, id: \.0) { value, label in
                        Text(label).tag(value)
                    }
                }
            }
            .formStyle(.grouped)
            if !moving {
                Text("Cellar copies the game to Store In when you first play and runs that copy. After that you can delete the original folder.")
                    .font(.caption).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let copyCost {
                Text(copyCost.message(moving: moving))
                    .font(.caption).foregroundStyle(copyCost.fits(moving: moving) ? Color.secondary : Color.red)
                    .fixedSize(horizontal: false, vertical: true)
            }

            if let error {
                Text(error).foregroundStyle(.red).font(.callout)
            }

            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(busy ? "Creating…" : "Add to Cellar") { create() }
                    .buttonStyle(.borderedProminent)
                    .disabled(busy || copyCost?.fits(moving: moving) == false || name.trimmingCharacters(in: .whitespaces).isEmpty || sourceURL == nil || executablePath.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 520)
        .task(id: [sourceURL, storageURL]) {
            copyCost = nil
            movesSource = false
            guard let source = sourceURL else { return }
            let storage = storageURL ?? defaultStorage
            let cost = await Task.detached { Self.copyCost(from: source, to: storage) }.value
            if !Task.isCancelled { copyCost = cost }
        }
        .task(id: sourceURL) {
            candidates = []
            guard let source = sourceURL else {
                scanningExecutables = false
                return
            }
            scanningExecutables = true
            let found = await Task.detached { ExecutableDiscovery.scan(in: source) }.value
            guard !Task.isCancelled else { return }
            candidates = found
            scanningExecutables = false
            if executablePath.trimmingCharacters(in: .whitespaces).isEmpty {
                executablePath = found.first(where: \.isRecommended)?.relativePath
                    ?? found.first?.relativePath
                    ?? ""
            }
        }
    }

    private func pickFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.prompt = "Select Game Folder"
        if panel.runModal() == .OK, let url = panel.url {
            let folderChanged = sourceURL != url
            sourceURL = url
            storageURL = Self.suggestedStorage(for: url, default: defaultStorage)
            if name.trimmingCharacters(in: .whitespaces).isEmpty || folderChanged {
                name = ExecutableDiscovery.suggestedGameName(for: url)
            }
            if folderChanged {
                executablePath = ""
            }
        }
    }

    private func pickStorage() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "Store Here"
        if panel.runModal() == .OK, let url = panel.url { storageURL = url }
    }

    private func create() {
        guard let source = sourceURL else { return }
        guard let wine = resolvedWine else {
            error = "No Wine runtime found. Click Install Runtime in Cellar or install Wine Stable first."
            return
        }
        let storage = storageURL ?? defaultStorage
        let targetRoot = storage.appendingPathComponent(slug).path

        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                try FileManager.default.createDirectory(at: storage, withIntermediateDirectories: true)
                try await DiscoveryClient.createGeneric(
                    root: targetRoot,
                    id: slug,
                    name: name.trimmingCharacters(in: .whitespaces),
                    exe: executablePath.trimmingCharacters(in: .whitespaces),
                    sourceRoot: source.path,
                    moveSource: moving,
                    wine: wine,
                    backend: backend
                )
                onCreated()
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}
