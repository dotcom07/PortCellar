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

        enum CodingKeys: String, CodingKey {
            case id, root, wine, moltenvk
            case supportsMsync = "supports_msync"
            case dxmtRoot = "dxmt_root"
            case dxvkRoot = "dxvk_root"
        }
    }

    struct LocalD3dMetal: Decodable, Equatable {
        let path: String
    }
}
