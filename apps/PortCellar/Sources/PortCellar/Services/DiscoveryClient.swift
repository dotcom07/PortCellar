import Foundation

enum Source: Hashable {
    case library, profiles, folder(URL)
}

enum DiscoveryClient {
    static func scan(_ source: Source) async throws -> Discovery {
        let bundle = Bundle.main.bundleURL
        let project = bundle.deletingLastPathComponent().deletingLastPathComponent()
        let process = Process()
        process.executableURL = bundle.appendingPathComponent("Contents/Helpers/portcellar")
        process.currentDirectoryURL = project
        var arguments = ["game", "discover"]
        switch source {
        case .library: break
        case .profiles: arguments += ["--modules", "modules"]
        case .folder(let url): arguments += ["--root", url.path]
        }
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
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let result = try decoder.decode(Discovery.self, from: data)
        guard result.version == 1 else { throw CocoaError(.coderReadCorrupt) }
        return result
    }
}
