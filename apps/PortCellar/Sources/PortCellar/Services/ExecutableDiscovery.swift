import Foundation

struct ExecutableCandidate: Identifiable, Hashable, Sendable {
    enum Role: String, Sendable {
        case game
        case launcher
        case helper
    }

    let relativePath: String
    let sizeBytes: Int64
    let role: Role
    let apiHint: String?
    let gogLabel: String?
    let score: Int
    var isRecommended: Bool = false

    var id: String { relativePath }

    var formattedSize: String {
        ByteCountFormatter.string(fromByteCount: sizeBytes, countStyle: .file)
    }

    var roleBadge: String? {
        switch role {
        case .game: return nil
        case .launcher: return "Launcher"
        case .helper: return "Helper"
        }
    }
}

enum ExecutableDiscovery {
    private struct GogTaskHint {
        let category: String?
        let isPrimary: Bool
        let name: String?
    }

    private struct GogInfoFile: Decodable {
        struct PlayTask: Decodable {
            let category: String?
            let isPrimary: Bool?
            let name: String?
            let path: String?
            let type: String?
        }
        let name: String?
        let playTasks: [PlayTask]?
    }

    private static let skippedDirectories: Set<String> = [
        "data", "content", "assets", "paks", "movies", "videos", "audio",
        "sound", "sounds", "music", "textures", "shaders", "localization",
        "locales", "language pack", "_commonredist", "redist", "redistributables",
        "directx", "dotnet", "vcredist", "__installer", "battleye",
        "easyanticheat", "easyanticheat_eos", "support", "digitaldeluxe",
        "dlc", "mods", "saves", "logs", "crashdumps", "cache", ".git", "drive_c",
    ]

    private static let helperKeywords: [String] = [
        "unins", "uninstall", "crash", "reporter", "handler", "setup",
        "install", "redist", "vcredist", "dxsetup", "dotnet", "checker",
        "updater", "update", "patcher", "webhelper", "cefprocess", "subprocess",
        "eula", "register", "activation", "benchmark", "dedicated", "server",
        "editor", "modmanager", "modtool", "battleye", "easyanticheat",
        "languageselect", "configtool", "prereq", "ueprereq", "touchup",
        "cleanup", "repair", "sysinfo", "dxweb", "ndp4", "physx", "openal",
        "7za", "ffmpeg", "crashdump",
    ]

    private static let maxDepth = 4
    private static let maxVisitedEntries = 20_000

    /// Scan a game folder for Windows executables and rank them using transparent heuristics.
    /// The top candidate (when not a helper utility) is marked `isRecommended = true`.
    nonisolated static func scan(in root: URL) -> [ExecutableCandidate] {
        let standardizedRoot = root.standardizedFileURL
        let gogHints = readGogTaskHints(in: standardizedRoot)
        let folderTokens = tokenize(standardizedRoot.lastPathComponent)

        var found = collectExecutables(
            in: standardizedRoot,
            skipLargeAssetDirs: true,
            gogHints: gogHints,
            folderTokens: folderTokens
        )
        if found.isEmpty {
            found = collectExecutables(
                in: standardizedRoot,
                skipLargeAssetDirs: false,
                gogHints: gogHints,
                folderTokens: folderTokens
            )
        }

        found.sort { lhs, rhs in
            if lhs.score != rhs.score { return lhs.score > rhs.score }
            if lhs.sizeBytes != rhs.sizeBytes { return lhs.sizeBytes > rhs.sizeBytes }
            return lhs.relativePath.localizedStandardCompare(rhs.relativePath) == .orderedAscending
        }

        if let bestIndex = found.firstIndex(where: { $0.role != .helper }) {
            found[bestIndex].isRecommended = true
        }
        return found
    }

    /// Detect a human-friendly game name from GOG metadata if present, falling back to folder name.
    nonisolated static func suggestedGameName(for root: URL) -> String {
        if let items = try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil) {
            for item in items where item.lastPathComponent.lowercased().hasPrefix("goggame-") && item.pathExtension.lowercased() == "info" {
                if let data = try? Data(contentsOf: item),
                   let parsed = try? JSONDecoder().decode(GogInfoFile.self, from: data),
                   let title = parsed.name?.trimmingCharacters(in: .whitespacesAndNewlines),
                   !title.isEmpty {
                    return title
                }
            }
        }
        return root.lastPathComponent
    }

    /// Convert a file URL inside `root` into a normalized relative path (`/` separators).
    nonisolated static func relativePath(of file: URL, inside root: URL) -> String? {
        let rootPath = root.standardizedFileURL.path
        let filePath = file.standardizedFileURL.path
        let prefix = rootPath.hasSuffix("/") ? rootPath : rootPath + "/"
        guard filePath.hasPrefix(prefix) else { return nil }
        let rel = String(filePath.dropFirst(prefix.count))
        return rel.isEmpty ? nil : rel
    }

    nonisolated private static func collectExecutables(
        in root: URL,
        skipLargeAssetDirs: Bool,
        gogHints: [String: GogTaskHint],
        folderTokens: Set<String>
    ) -> [ExecutableCandidate] {
        let fm = FileManager.default
        let keys: Set<URLResourceKey> = [.isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey]
        var results: [ExecutableCandidate] = []
        var visited = 0

        func walk(_ directory: URL, relPrefix: String, depth: Int) {
            guard depth <= maxDepth, visited < maxVisitedEntries else { return }
            guard let items = try? fm.contentsOfDirectory(
                at: directory,
                includingPropertiesForKeys: Array(keys),
                options: [.skipsHiddenFiles]
            ) else { return }

            for item in items {
                visited += 1
                if visited >= maxVisitedEntries { return }
                guard let values = try? item.resourceValues(forKeys: keys) else { continue }
                if values.isSymbolicLink == true { continue }

                let name = item.lastPathComponent
                let relPath = relPrefix.isEmpty ? name : "\(relPrefix)/\(name)"

                if values.isDirectory == true {
                    if skipLargeAssetDirs, skippedDirectories.contains(name.lowercased()) {
                        continue
                    }
                    walk(item, relPrefix: relPath, depth: depth + 1)
                } else if values.isRegularFile == true, item.pathExtension.lowercased() == "exe" {
                    let size = Int64(values.fileSize ?? 0)
                    let hint = gogHints[relPath.lowercased()]
                    let candidate = classify(
                        relativePath: relPath,
                        depth: depth,
                        sizeBytes: size,
                        gogHint: hint,
                        folderTokens: folderTokens
                    )
                    results.append(candidate)
                }
            }
        }

        walk(root, relPrefix: "", depth: 1)
        return results
    }

    nonisolated private static func classify(
        relativePath: String,
        depth: Int,
        sizeBytes: Int64,
        gogHint: GogTaskHint?,
        folderTokens: Set<String>
    ) -> ExecutableCandidate {
        let lowerPath = relativePath.lowercased()
        let filename = (relativePath as NSString).lastPathComponent
        let stem = (filename as NSString).deletingPathExtension.lowercased()

        let isHelperByName = helperKeywords.contains(where: { stem.contains($0) })
            || stem.hasSuffix("_be")
            || stem.hasPrefix("be_")
            || stem.hasPrefix("eac_")
            || stem.hasSuffix("_eac")
            || lowerPath.contains("/redist")
            || lowerPath.contains("/_commonredist")
            || lowerPath.contains("/prereq")
            || lowerPath.contains("/crash")

        let isLauncherByName = !isHelperByName && (
            stem.contains("launcher")
                || stem == "play"
                || stem.hasPrefix("play")
                || gogHint?.category?.lowercased() == "launcher"
        )

        let role: ExecutableCandidate.Role = if isHelperByName {
            .helper
        } else if isLauncherByName {
            .launcher
        } else {
            .game
        }

        let apiHint: String? = if stem.contains("dx11") || stem.contains("d3d11") {
            "DirectX 11"
        } else if stem.contains("dx12") || stem.contains("d3d12") {
            "DirectX 12"
        } else if stem.contains("vulkan") || stem.hasSuffix("_vk") || stem.hasSuffix("-vk") {
            "Vulkan"
        } else {
            nil
        }

        var score = 0
        switch role {
        case .game:
            score += 100
        case .launcher:
            score += 55
        case .helper:
            score -= 400
        }

        // Main game binaries are typically much larger than launchers or helper tools.
        if sizeBytes >= 50_000_000 {
            score += 90
        } else if sizeBytes >= 10_000_000 {
            score += 70
        } else if sizeBytes >= 2_000_000 {
            score += 45
        } else if sizeBytes >= 500_000 {
            score += 20
        } else if sizeBytes < 200_000 {
            score -= 20
        }

        // macOS DXMT runs DirectX 11 natively over Metal; prefer DX11 when multiple APIs ship.
        switch apiHint {
        case "DirectX 11":
            score += 45
        case "DirectX 12":
            score -= 10
        case "Vulkan":
            score -= 25
        default:
            break
        }

        // Unreal Engine shipping binaries are almost always the actual game executable.
        if stem.contains("-shipping") || lowerPath.contains("binaries/win64/") {
            score += 60
        }

        if let gogHint {
            if gogHint.category?.lowercased() == "game" {
                score += 30
            } else if gogHint.isPrimary && role != .helper {
                score += 15
            }
        }

        if depth <= 2 {
            score += 15
        } else if depth >= 4 {
            score -= 10
        }

        if stem.contains("win64") || stem.contains("x64") || stem.hasSuffix("64") {
            score += 15
        } else if stem.contains("win32") || stem.contains("x86") {
            score -= 10
        }

        let stemTokens = tokenize(stem)
        if !folderTokens.isEmpty && !stemTokens.isDisjoint(with: folderTokens) {
            score += 25
        }

        return ExecutableCandidate(
            relativePath: relativePath,
            sizeBytes: sizeBytes,
            role: role,
            apiHint: apiHint,
            gogLabel: gogHint?.name,
            score: score
        )
    }

    nonisolated private static func readGogTaskHints(in root: URL) -> [String: GogTaskHint] {
        var hints: [String: GogTaskHint] = [:]
        let fm = FileManager.default

        func parseDirectory(_ dir: URL, prefix: String) {
            guard let items = try? fm.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil) else { return }
            for item in items where item.lastPathComponent.lowercased().hasPrefix("goggame-") && item.pathExtension.lowercased() == "info" {
                guard let data = try? Data(contentsOf: item),
                      let parsed = try? JSONDecoder().decode(GogInfoFile.self, from: data),
                      let tasks = parsed.playTasks else { continue }
                for task in tasks {
                    guard let rawPath = task.path?.trimmingCharacters(in: .whitespacesAndNewlines),
                          !rawPath.isEmpty else { continue }
                    let normalized = rawPath.replacingOccurrences(of: "\\", with: "/")
                    let fullRel = prefix.isEmpty ? normalized : "\(prefix)/\(normalized)"
                    hints[fullRel.lowercased()] = GogTaskHint(
                        category: task.category,
                        isPrimary: task.isPrimary == true,
                        name: task.name
                    )
                }
            }
        }

        parseDirectory(root, prefix: "")
        // Also check one level down in case the user picked a wrapper folder containing the game dir.
        if hints.isEmpty,
           let children = try? fm.contentsOfDirectory(at: root, includingPropertiesForKeys: [.isDirectoryKey], options: [.skipsHiddenFiles]) {
            for child in children where (try? child.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true {
                let name = child.lastPathComponent
                if !skippedDirectories.contains(name.lowercased()) {
                    parseDirectory(child, prefix: name)
                }
            }
        }
        return hints
    }

    nonisolated private static func tokenize(_ text: String) -> Set<String> {
        let stopWords: Set<String> = ["the", "and", "for", "of", "game", "edition", "legacy", "win64", "bin", "exe"]
        let parts = text.lowercased().split { !$0.isLetter && !$0.isNumber }
        return Set(parts.map(String.init).filter { $0.count >= 2 && !stopWords.contains($0) })
    }
}
