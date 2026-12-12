import Foundation

enum Source: Hashable {
    case library, profiles, folder(URL)
}

enum DiscoveryClient {
    static func scan(_ source: Source) async throws -> Discovery {
        var arguments = ["game", "discover"]
        switch source {
        case .library: break
        case .profiles: arguments += ["--modules", "modules"]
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

    static func setupGraphics() async throws {
        _ = try await run(["runtime", "setup-graphics", "--component", "all", "--confirm"])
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

    static func launchManaged(root: String) async throws {
        _ = try await run(["game", "installation", "launch", "--root", root])
    }

    static func stopManaged(root: String) async throws {
        _ = try await run(["game", "installation", "stop", "--root", root])
    }

    static func setBackend(root: String, backend: String) async throws {
        _ = try await run(["game", "installation", "set-backend", "--root", root, "--backend", backend])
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
        ])
    }

    private static func run(_ arguments: [String]) async throws -> Data {
        let bundle = Bundle.main.bundleURL
        let project = bundle.deletingLastPathComponent().deletingLastPathComponent()
        let process = Process()
        process.executableURL = bundle.appendingPathComponent("Contents/Helpers/portcellar")
        process.currentDirectoryURL = project
        process.arguments = arguments
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        try process.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw NSError(domain: "Discovery", code: Int(process.terminationStatus),
                          userInfo: [NSLocalizedDescriptionKey: String(decoding: data.prefix(500), as: UTF8.self)])
        }
        return data
    }
}
