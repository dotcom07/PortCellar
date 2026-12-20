import Foundation

struct Discovery: Decodable {
    let version: Int
    var entries: [Entry]
    let skipped: Int
    let truncated: Bool
    var windowsSteam: [String]? = nil
    var managedSteam: Bool? = nil
    var launchers: [Launcher]? = nil

    struct Launcher: Decodable, Identifiable, Equatable {
        let id: String
        let name: String
        let installed: Bool
        let clientPath: String?
        let storeRoot: String
    }

    struct Entry: Decodable, Identifiable {
        enum Kind: String, Decodable {
            case managed, profile, steam, gog, executable, shortcut
        }
        let kind: Kind
        var name: String
        let detail: String
        let path: String
        let moduleId: String?
        let iconSource: String?
        var id: String { kind == .profile ? path + "\0" + detail : path }

        var steamAppId: String? {
            guard kind == .steam, detail.hasPrefix("Steam App ID ") else { return nil }
            let raw = String(detail.dropFirst("Steam App ID ".count))
            return !raw.isEmpty && raw.allSatisfy(\.isASCII) && raw.allSatisfy(\.isNumber) ? raw : nil
        }

        var gogGameId: String? {
            guard kind == .gog, detail.hasPrefix("GOG Game ") else { return nil }
            let raw = String(detail.dropFirst("GOG Game ".count))
            return !raw.isEmpty && raw.allSatisfy(\.isASCII) && raw.allSatisfy(\.isNumber) ? raw : nil
        }

        var isGenericManaged: Bool {
            kind == .managed && moduleId == "generic"
        }
    }

    // Group only catalog-module records with a shared module identity. Generic containers
    // and loose files stay distinct because their names or paths are independent.
    mutating func groupGames(profiles: [Entry]) {
        let titles = Dictionary(profiles.compactMap { profile in
            profile.moduleId.map { ($0, profile.name) }
        }, uniquingKeysWith: { first, _ in first })
        var games: [String: Entry] = [:]
        var independent: [Entry] = []
        for var entry in entries {
            guard entry.kind == .managed, let module = entry.moduleId, module != "generic" else {
                independent.append(entry)
                continue
            }
            if let previous = games[module], previous.iconSource != nil || entry.iconSource == nil {
                continue
            }
            entry.name = titles[module] ?? module.replacingOccurrences(of: "-", with: " ").capitalized
            games[module] = entry
        }
        entries = (independent + games.values).sorted {
            let order = $0.name.localizedStandardCompare($1.name)
            return order == .orderedSame ? $0.path < $1.path : order == .orderedAscending
        }
    }
}

struct RuntimeStatus: Decodable, Equatable {
    let cellarRoot: String
    let bundles: [BundleInfo]
    let graphics: GraphicsLayers?
    let localD3dmetal: LocalD3dMetal?
    var previousD3dmetal: LocalD3dMetal?
    var d3dmetalRelease: D3dMetalRelease?
    var hostMacos: Int?
    var runtimeUpdateAvailable: Bool?

    var hasRuntimeBundle: Bool {
        !bundles.isEmpty
    }

    var hasGraphicsLayers: Bool {
        graphics?.dxmtRoot != nil || graphics?.dxvkRoot != nil ||
            bundles.contains { $0.dxmtRoot != nil || $0.dxvkRoot != nil }
    }

    var isRuntimeReady: Bool {
        hasRuntimeBundle && hasGraphicsLayers
    }

    enum CodingKeys: String, CodingKey {
        case cellarRoot = "cellar_root"
        case bundles
        case graphics
        case localD3dmetal = "local_d3dmetal"
        case previousD3dmetal = "previous_d3dmetal"
        case d3dmetalRelease = "d3dmetal_release"
        case hostMacos = "host_macos"
        case runtimeUpdateAvailable = "runtime_update_available"
    }

    struct GraphicsLayers: Decodable, Equatable {
        let dxmtRoot: String?
        let dxvkRoot: String?
        let appBundledRuntime: String?

        enum CodingKeys: String, CodingKey {
            case dxmtRoot = "dxmt_root"
            case dxvkRoot = "dxvk_root"
            case appBundledRuntime = "app_bundled_runtime"
        }
    }

    struct BundleInfo: Decodable, Identifiable, Equatable {
        let id: String
        let root: String
        let wine: String
        let supportsMsync: Bool
        let dxmtRoot: String?
        let dxvkRoot: String?
        let moltenvk: String?
        let hasVkd3d: Bool?

        enum CodingKeys: String, CodingKey {
            case id, root, wine, moltenvk
            case supportsMsync = "supports_msync"
            case dxmtRoot = "dxmt_root"
            case dxvkRoot = "dxvk_root"
            case hasVkd3d = "has_vkd3d"
        }
    }

    struct LocalD3dMetal: Decodable, Equatable, Hashable {
        let path: String
        var version: String?
        var appleSigned: Bool?
        var hasMetalfxBridge: Bool?

        enum CodingKeys: String, CodingKey {
            case path, version
            case appleSigned = "apple_signed"
            case hasMetalfxBridge = "has_metalfx_bridge"
        }
    }

    struct D3dMetalRelease: Decodable, Equatable {
        let gptk: String
        let minMacos: Int
        let renderingVerified: Bool
        let note: String

        enum CodingKeys: String, CodingKey {
            case gptk, note
            case minMacos = "min_macos"
            case renderingVerified = "rendering_verified"
        }
    }
}

struct UpdateCheck: Decodable, Equatable {
    let currentVersion: String
    let latestTag: String
    let latestVersion: String
    let updateAvailable: Bool
    let prerelease: Bool
    let variant: String
    let assetName: String
    let downloadUrl: String
    let checksumsUrl: String
    let releaseUrl: String
    let releaseNotes: String
    let appPath: String?
    let inPlaceSupported: Bool

    enum CodingKeys: String, CodingKey {
        case prerelease, variant
        case currentVersion = "current_version"
        case latestTag = "latest_tag"
        case latestVersion = "latest_version"
        case updateAvailable = "update_available"
        case assetName = "asset_name"
        case downloadUrl = "download_url"
        case checksumsUrl = "checksums_url"
        case releaseUrl = "release_url"
        case releaseNotes = "release_notes"
        case appPath = "app_path"
        case inPlaceSupported = "in_place_supported"
    }
}

struct StagedUpdate: Decodable, Equatable {
    let check: UpdateCheck
    let stageDir: String
    let stagedApp: String
    let targetApp: String
    let archiveSha256: String

    enum CodingKeys: String, CodingKey {
        case check
        case stageDir = "stage_dir"
        case stagedApp = "staged_app"
        case targetApp = "target_app"
        case archiveSha256 = "archive_sha256"
    }
}

struct UninstallPlan: Decodable, Equatable {
    let cellarRoot: String
    let keepSaves: Bool
    let targets: [Target]
    let preserved: [String]
    let totalBytes: UInt64

    struct Target: Decodable, Equatable, Hashable {
        let kind: String
        let path: String
        let bytes: UInt64
    }

    enum CodingKeys: String, CodingKey {
        case targets, preserved
        case cellarRoot = "cellar_root"
        case keepSaves = "keep_saves"
        case totalBytes = "total_bytes"
    }
}

struct CompatDbStats: Decodable, Equatable {
    let totalEntries: Int
    let umuProtonfixesEntries: Int
    let pcgamingwikiEntries: Int?
    let protondbEntries: Int?
    let macosOverrideEntries: Int
    let upstreamLicense: String

    enum CodingKeys: String, CodingKey {
        case totalEntries = "total_entries"
        case umuProtonfixesEntries = "umu_protonfixes_entries"
        case pcgamingwikiEntries = "pcgamingwiki_entries"
        case protondbEntries = "protondb_entries"
        case macosOverrideEntries = "macos_override_entries"
        case upstreamLicense = "upstream_license"
    }
}

struct CompatFix: Decodable, Identifiable, Equatable {
    let store: String
    let storeId: String
    let title: String
    let sources: [String]
    let portcellarMacos: PortCellarMacosData?
    let externalReference: ExternalReferenceData?
    let backendDecision: BackendDecision?
    let sourceUrl: String?
    let moduleId: String?
    let recommendedBackend: String?
    let dependencies: [String]
    let unmappedVerbs: [String]
    let dllOverrides: [String: String]
    let env: [String: String]
    let argsAppend: [String]
    let advisoryNotes: [String]
    let anticheatWarning: String?

    var id: String { "\(store)/\(storeId)" }

    enum CodingKeys: String, CodingKey {
        case store, title, sources, dependencies, env
        case storeId = "store_id"
        case portcellarMacos = "portcellar_macos"
        case externalReference = "external_reference"
        case backendDecision = "backend_decision"
        case sourceUrl = "source_url"
        case moduleId = "module_id"
        case recommendedBackend = "recommended_backend"
        case unmappedVerbs = "unmapped_verbs"
        case dllOverrides = "dll_overrides"
        case argsAppend = "args_append"
        case advisoryNotes = "advisory_notes"
        case anticheatWarning = "anticheat_warning"
    }

    struct PortCellarMacosData: Decodable, Equatable {
        let authority: String
        let moduleId: String?
        let recommendedBackend: String?
        let notes: String?

        enum CodingKeys: String, CodingKey {
            case authority, notes
            case moduleId = "module_id"
            case recommendedBackend = "recommended_backend"
        }
    }

    struct BackendDecision: Decodable, Equatable {
        let backend: String
        let evidenceTier: String
        let reason: String

        enum CodingKeys: String, CodingKey {
            case backend, reason
            case evidenceTier = "evidence_tier"
        }
    }

    struct ExternalReferenceData: Decodable, Equatable {
        let pcgamingwiki: PcGamingWikiRef?
        let protondb: ProtonDbRef?
    }

    struct PcGamingWikiRef: Decodable, Equatable {
        let pageUrl: String
        let engines: [String]
        let graphicsApis: [String]
        let savePaths: [String]
        let configPaths: [String]

        enum CodingKeys: String, CodingKey {
            case engines
            case pageUrl = "page_url"
            case graphicsApis = "graphics_apis"
            case savePaths = "save_paths"
            case configPaths = "config_paths"
        }
    }

    struct ProtonDbRef: Decodable, Equatable {
        let linuxProtonOnly: Bool
        let tier: String
        let confidence: String
        let totalReports: Int
        let url: String

        enum CodingKeys: String, CodingKey {
            case tier, confidence, url
            case linuxProtonOnly = "linux_proton_only"
            case totalReports = "total_reports"
        }
    }
}

struct InstallationInfo: Decodable, Equatable {
    let id: String
    let name: String
    let root: String
    let windowsExe: String
    let gameDir: String
    let sourceRoot: String
    let backend: String
    let effectiveBackend: String

    enum CodingKeys: String, CodingKey {
        case id, name, root, backend
        case windowsExe = "windows_exe"
        case gameDir = "game_dir"
        case sourceRoot = "source_root"
        case effectiveBackend = "effective_backend"
    }
}

struct SteamLibraryDrive: Decodable, Identifiable, Equatable {
    let drive: String
    let path: String
    let mounted: Bool

    var id: String { drive }
    var windowsRoot: String { "\(drive):\\" }
}
