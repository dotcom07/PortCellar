import XCTest
@testable import PortCellar

final class DiscoveryTests: XCTestCase {
    func testGroupByModuleAndPreferLocalArtworkWithoutCombiningUnrelatedFiles() {
        let profile = Discovery.Entry(kind: .profile, name: "Example", detail: "Route",
                                      path: "/module", moduleId: "example", iconSource: nil)
        let records = [
            Discovery.Entry(kind: .managed, name: "Installer", detail: "a", path: "/a",
                            moduleId: "example", iconSource: nil),
            Discovery.Entry(kind: .managed, name: "Debug", detail: "b", path: "/b",
                            moduleId: "example", iconSource: "/b/game.exe"),
            Discovery.Entry(kind: .executable, name: "Example", detail: "x86", path: "/c",
                            moduleId: nil, iconSource: "/c"),
            Discovery.Entry(kind: .executable, name: "Example", detail: "x86", path: "/d",
                            moduleId: nil, iconSource: "/d")
        ]
        var result = Discovery(version: 1, entries: records, skipped: 0, truncated: false)
        result.groupGames(profiles: [profile, profile])
        XCTAssertEqual(result.entries.map(\.name), ["Example", "Example", "Example"])
        XCTAssertEqual(result.entries.map(\.path), ["/b", "/c", "/d"])
    }

    func testSteamPathsAreOptionalAndSeparateFromGames() throws {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let empty = #"{"version":1,"entries":[],"skipped":0,"truncated":false}"#
        XCTAssertNil(try decoder.decode(Discovery.self, from: Data(empty.utf8)).windowsSteam)
        let found = #"{"version":1,"entries":[],"skipped":0,"truncated":false,"windows_steam":["/A/Steam.exe"]}"#
        let library = try decoder.decode(Discovery.self, from: Data(found.utf8))
        XCTAssertEqual(library.windowsSteam, ["/A/Steam.exe"])
        XCTAssertTrue(library.entries.isEmpty)
    }

    func testTruncatedExecutableFallsBackToInitial() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: file) }
        var data = Data(repeating: 255, count: 64)
        data[0] = 77
        data[1] = 90
        try data.write(to: file)
        let image = await GameIcon.thumbnail(at: file.resolvingSymlinksInPath().path)
        XCTAssertNil(image)
    }
}
