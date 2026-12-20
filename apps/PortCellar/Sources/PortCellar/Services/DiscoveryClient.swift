import Foundation

enum Source: Hashable {
    case library, profiles, folder(URL)
}

enum DiscoveryClient {
    /// `skipLinked` leaves out games stored on other drives, whose reads can wait on a macOS prompt.
    static func scan(_ source: Source, skipLinked: Bool = false) async throws -> Discovery {
        var arguments = ["game", "discover"]
        switch source {
        case .library: if skipLinked { arguments.append("--skip-linked") }
        case .profiles: arguments += ["--modules", resolvedModulesPath()]
        case .folder(let url): arguments += ["--root", url.path]
        }
        let data = try await run(arguments)
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let result = try decoder.decode(Discovery.self, from: data)
        guard result.version == 1 else { throw CocoaError(.coderReadCorrupt) }
        return result
    }

    static func runtimes() async throws -> RuntimeStatus {
        let data = try await run(["runtime", "list", "--json"])
        return try JSONDecoder().decode(RuntimeStatus.self, from: data)
    }

    static func setupRuntime() async throws {
        _ = try await run(["runtime", "setup", "--confirm"])
    }

    static func setupGraphics() async throws {
        _ = try await run(["runtime", "setup-graphics", "--component", "all", "--confirm"])
    }

    static func detectD3dMetal() async throws -> [RuntimeStatus.LocalD3dMetal] {
        let data = try await run(["runtime", "detect-d3dmetal", "--json"])
        return try JSONDecoder().decode([RuntimeStatus.LocalD3dMetal].self, from: data)
    }

    /// Callers must have collected the user's acknowledgement of Apple's GPTK license.
    static func importD3dMetal(path: String) async throws {
        _ = try await run(["runtime", "import-d3dmetal", "--path", path, "--confirm", "--accept-apple-license"])
    }

    /// Callers must have collected the user's acknowledgement of Apple's GPTK license.
    static func linkD3dMetal(path: String) async throws {
        _ = try await run(["runtime", "bind-d3dmetal", "--path", path, "--confirm", "--accept-apple-license"])
    }

    static func unlinkD3dMetal() async throws {
        _ = try await run(["runtime", "unbind-d3dmetal", "--confirm"])
    }

    static func rollbackD3dMetal() async throws {
        _ = try await run(["runtime", "rollback-d3dmetal", "--confirm"])
    }

    static func planUninstall(keepSaves: Bool, removeApp: Bool = false) async throws -> UninstallPlan {
        var args = ["uninstall", keepSaves ? "--keep-saves" : "--delete-saves", "--json"]
        if removeApp { args.append("--remove-app") }
        let data = try await run(args)
        return try JSONDecoder().decode(UninstallPlan.self, from: data)
    }

    static func executeUninstall(keepSaves: Bool) async throws {
        _ = try await run(["uninstall", keepSaves ? "--keep-saves" : "--delete-saves", "--confirm"])
    }

    static func checkUpdate() async throws -> UpdateCheck {
        let data = try await run(["update", "--check", "--json"])
        return try JSONDecoder().decode(UpdateCheck.self, from: data)
    }

    static func stageUpdate(force: Bool = false) async throws -> StagedUpdate {
        var args = ["update", "--stage", "--json"]
        if force { args.append("--force") }
        let data = try await run(args)
        return try JSONDecoder().decode(StagedUpdate.self, from: data)
    }

    static func installStagedUpdateAndRelaunch(_ staged: StagedUpdate) {
        let pid = ProcessInfo.processInfo.processIdentifier
        let script = """
        for _ in $(seq 1 100); do
          kill -0 "$1" 2>/dev/null || break
          sleep 0.2
        done
        TARGET="$2"
        STAGED="$3"
        STAGE_DIR="$4"
        PREV="$STAGE_DIR/previous.app"
        if [ -e "$TARGET" ]; then
          [ "$(defaults read "$TARGET/Contents/Info" CFBundleIdentifier 2>/dev/null)" = "org.portcellar.PortCellar" ] || exit 1
          mv "$TARGET" "$PREV" || exit 1
        fi
        if ! /usr/bin/ditto "$STAGED" "$TARGET" || ! /usr/bin/codesign --verify --deep --strict "$TARGET"; then
          rm -rf "$TARGET"
          [ -d "$PREV" ] && mv "$PREV" "$TARGET"
          exit 1
        fi
        rm -rf "$STAGE_DIR"
        /usr/bin/open "$TARGET"
        """
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/bin/sh")
        proc.arguments = [
            "-c", script, "--",
            String(pid), staged.targetApp, staged.stagedApp, staged.stageDir,
        ]
        proc.standardInput = FileHandle.nullDevice
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = FileHandle.nullDevice
        try? proc.run()
    }

    static func compatStats() async throws -> CompatDbStats {
        let data = try await run(["compat", "stats", "--json"])
        return try JSONDecoder().decode(CompatDbStats.self, from: data)
    }

    static func compatLookup(store: String, id: String) async throws -> CompatFix? {
        let data = try await run(["compat", "lookup", "--store", store, "--id", id, "--json"])
        return try JSONDecoder().decode(CompatFix?.self, from: data)
    }

    enum SteamAction {
        case install, open
    }

    enum LauncherAction: Equatable {
        case install, open, delete(backupSaves: Bool)
    }

    static func steam(_ action: SteamAction) async throws {
        _ = try await run(action == .install ? ["steam", "setup", "--confirm"] : ["steam", "open"])
    }

    static func launcher(_ id: String, action: LauncherAction) async throws {
        switch action {
        case .install:
            _ = try await run(["launcher", "setup", id, "--confirm"])
        case .open:
            _ = try await run(["launcher", "open", id])
        case .delete(let backupSaves):
            var args = ["launcher", "delete", id]
            if backupSaves { args.append("--backup-saves") }
            args.append("--confirm")
            _ = try await run(args)
        }
    }

    static func launchSteamGame(appId: String) async throws {
        _ = try await run(["steam", "launch", appId])
    }

    static func setSteamBackend(appId: String, backend: String) async throws {
        _ = try await run(["steam", "set-backend", appId, backend])
    }

    static func steamLibraries() async throws -> [SteamLibraryDrive] {
        let data = try await run(["steam", "libraries", "--json"])
        return try JSONDecoder().decode([SteamLibraryDrive].self, from: data)
    }

    static func addSteamLibrary(path: String) async throws {
        _ = try await run(["steam", "add-library", "--path", path])
    }

    static func removeSteamLibrary(drive: String) async throws {
        _ = try await run(["steam", "remove-library", "--drive", drive])
    }

    static func launchManaged(root: String) async throws {
        _ = try await run(["game", "installation", "launch", "--root", root])
    }

    static func stopManaged(root: String) async throws {
        _ = try await run(["game", "installation", "stop", "--root", root])
    }

    static func setBackend(root: String, backend: String) async throws {
        _ = try await run(["game", "installation", "set-backend", "--root", root, "--backend", backend])
    }

    static func installationInfo(root: String) async throws -> InstallationInfo {
        let data = try await run(["game", "installation", "info", "--root", root, "--json"])
        return try JSONDecoder().decode(InstallationInfo.self, from: data)
    }

    static func setExecutable(root: String, exe: String) async throws {
        _ = try await run(["game", "installation", "set-exe", "--root", root, "--exe", exe])
    }

    static func deleteManaged(root: String, backupSaves: Bool) async throws {
        var args = ["game", "installation", "delete", "--root", root]
        if backupSaves { args.append("--backup-saves") }
        args.append("--confirm")
        _ = try await run(args)
    }

    static func createGeneric(
        root: String,
        id: String,
        name: String,
        exe: String,
        sourceRoot: String,
        moveSource: Bool,
        wine: String,
        backend: String
    ) async throws {
        _ = try await run([
            "game", "installation", "create-generic",
            "--root", root,
            "--id", id,
            "--name", name,
            "--exe", exe,
            "--source-root", sourceRoot,
            "--wine", wine,
            "--backend", backend,
        ] + (moveSource ? ["--move-source"] : []))
        // The icon is read from the staged game. Play stages it again and reports any failure.
        _ = try? await run(["game", "installation", "prepare", "--root", root])
    }

    private static func resolvedModulesPath() -> String {
        let bundle = Bundle.main.bundleURL
        let projectModules = bundle.deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("modules")
        if FileManager.default.fileExists(atPath: projectModules.path) {
            return projectModules.path
        }
        let bundledModules = bundle.appendingPathComponent("Contents/Resources/modules")
        if FileManager.default.fileExists(atPath: bundledModules.path) {
            return bundledModules.path
        }
        return "modules"
    }

    private static func run(_ arguments: [String]) async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let bundle = Bundle.main.bundleURL
                    let project = bundle.deletingLastPathComponent().deletingLastPathComponent()
                    let isSourceCheckout = FileManager.default.fileExists(
                        atPath: project.appendingPathComponent("Cargo.toml").path
                    )
                    let process = Process()
                    process.executableURL = bundle.appendingPathComponent("Contents/Helpers/portcellar")
                    process.currentDirectoryURL = isSourceCheckout ? project : FileManager.default.homeDirectoryForCurrentUser
                    process.arguments = arguments
                    let pipe = Pipe()
                    process.standardOutput = pipe
                    process.standardError = pipe
                    try process.run()
                    let data = pipe.fileHandleForReading.readDataToEndOfFile()
                    process.waitUntilExit()
                    guard process.terminationStatus == 0 else {
                        continuation.resume(throwing: NSError(
                            domain: "Discovery",
                            code: Int(process.terminationStatus),
                            userInfo: [NSLocalizedDescriptionKey: String(decoding: data.prefix(500), as: UTF8.self)]
                        ))
                        return
                    }
                    continuation.resume(returning: data)
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }
}
