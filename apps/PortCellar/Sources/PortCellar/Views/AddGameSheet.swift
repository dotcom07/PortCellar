import SwiftUI

struct AddGameSheet: View {
    let runtimeStatus: RuntimeStatus?
    let onCreated: () -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var name = ""
    @State private var sourceURL: URL?
    @State private var executablePath = ""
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
            Text("Create an isolated Cellar container for any standalone or GOG game folder. Original files stay untouched.")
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
                TextField("Relative Executable (e.g. Game.exe)", text: $executablePath)
                Picker("Graphics Backend", selection: $backend) {
                    ForEach(backends, id: \.0) { value, label in
                        Text(label).tag(value)
                    }
                }
            }
            .formStyle(.grouped)

            if let error {
                Text(error).foregroundStyle(.red).font(.callout)
            }

            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(busy ? "Creating…" : "Add to Cellar") { create() }
                    .buttonStyle(.borderedProminent)
                    .disabled(busy || name.trimmingCharacters(in: .whitespaces).isEmpty || sourceURL == nil || executablePath.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 480)
    }

    private func pickFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.prompt = "Select Game Folder"
        if panel.runModal() == .OK, let url = panel.url {
            sourceURL = url
            if name.isEmpty { name = url.lastPathComponent }
            if executablePath.isEmpty,
               let items = try? FileManager.default.contentsOfDirectory(at: url, includingPropertiesForKeys: nil),
               let exe = items.first(where: { $0.pathExtension.lowercased() == "exe" && !$0.lastPathComponent.lowercased().contains("unins") }) {
                executablePath = exe.lastPathComponent
            }
        }
    }

    private func create() {
        guard let source = sourceURL else { return }
        guard let wine = resolvedWine else {
            error = "No Wine runtime found. Click Install Runtime in Cellar or install Wine Stable first."
            return
        }
        let cellarRoot = runtimeStatus?.cellarRoot ?? (FileManager.default.currentDirectoryPath + "/.portcellar")
        let installationsDir = cellarRoot + "/installations"
        try? FileManager.default.createDirectory(atPath: installationsDir, withIntermediateDirectories: true)
        let targetRoot = installationsDir + "/" + slug

        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                try await DiscoveryClient.createGeneric(
                    root: targetRoot,
                    id: slug,
                    name: name.trimmingCharacters(in: .whitespaces),
                    exe: executablePath.trimmingCharacters(in: .whitespaces),
                    sourceRoot: source.path,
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
