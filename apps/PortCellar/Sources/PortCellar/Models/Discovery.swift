import Foundation

struct Discovery: Decodable {
    let version: Int
    var entries: [Entry]
    let skipped: Int
    let truncated: Bool
    var windowsSteam: [String]? = nil

    struct Entry: Decodable, Identifiable {
        enum Kind: String, Decodable {
            case managed, profile, steam, executable, shortcut
        }
        let kind: Kind
        var name: String
        let detail: String
        let path: String
        let moduleId: String?
        let iconSource: String?
        var id: String { kind == .profile ? path + "\0" + detail : path }
    }

    // Group only records with a shared module identity. File names alone can collide.
    mutating func groupGames(profiles: [Entry]) {
        let titles = Dictionary(profiles.compactMap { profile in
            profile.moduleId.map { ($0, profile.name) }
        }, uniquingKeysWith: { first, _ in first })
        var games: [String: Entry] = [:]
        var files: [Entry] = []
        for var entry in entries {
            guard entry.kind == .managed, let module = entry.moduleId else {
                files.append(entry)
                continue
            }
            if let previous = games[module], previous.iconSource != nil || entry.iconSource == nil {
                continue
            }
            entry.name = titles[module] ?? module.replacingOccurrences(of: "-", with: " ").capitalized
            games[module] = entry
        }
        entries = (files + games.values).sorted {
            let order = $0.name.localizedStandardCompare($1.name)
            return order == .orderedSame ? $0.path < $1.path : order == .orderedAscending
        }
    }
}
