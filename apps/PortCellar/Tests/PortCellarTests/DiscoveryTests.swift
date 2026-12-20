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

    func testGenericInstallationsStayDistinctDuringGrouping() {
        let records = [
            Discovery.Entry(kind: .managed, name: "Alpha", detail: "alpha", path: "/installations/alpha",
                            moduleId: "generic", iconSource: "/installations/alpha/stage/game/Alpha.exe"),
            Discovery.Entry(kind: .managed, name: "Beta", detail: "beta", path: "/installations/beta",
                            moduleId: "generic", iconSource: "/installations/beta/stage/game/Beta.exe"),
        ]
        var result = Discovery(version: 1, entries: records, skipped: 0, truncated: false)
        result.groupGames(profiles: [])
        XCTAssertEqual(result.entries.map(\.name), ["Alpha", "Beta"])
        XCTAssertTrue(result.entries.allSatisfy(\.isGenericManaged))
    }

    func testStorageStaysInTheCellarUnlessTheGameIsOnAnotherDrive() {
        let temporary = FileManager.default.temporaryDirectory
        let fallback = temporary.appendingPathComponent("missing/installations")
        XCTAssertEqual(AddGameSheet.suggestedStorage(for: temporary, default: fallback), fallback)
        XCTAssertEqual(AddGameSheet.suggestedStorage(for: temporary.appendingPathComponent("none"), default: fallback), fallback)
    }

    func testMovingNeedsNoRoomForASecondCopy() {
        XCTAssertTrue(AddGameSheet.CopyCost.shared.fits(moving: false))
        XCTAssertFalse(AddGameSheet.CopyCost.shared.canMove)
        let free = AddGameSheet.CopyCost.prefix
        let tight = AddGameSheet.CopyCost.full(game: 1, free: free, canMove: true)
        XCTAssertFalse(tight.fits(moving: false))
        XCTAssertTrue(tight.message(moving: false).contains("Choose Move"))
        XCTAssertTrue(tight.fits(moving: true))
        let otherDrive = AddGameSheet.CopyCost.full(game: 1, free: free, canMove: false)
        XCTAssertFalse(otherDrive.message(moving: false).contains("Choose Move"))
    }

    func testSteamPathsAreOptionalAndSeparateFromGames() throws {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let empty = #"{"version":1,"entries":[],"skipped":0,"truncated":false}"#
        XCTAssertNil(try decoder.decode(Discovery.self, from: Data(empty.utf8)).windowsSteam)
        let found = #"{"version":1,"entries":[],"skipped":0,"truncated":false,"windows_steam":["/A/Steam.exe"]}"#
        let library = try decoder.decode(Discovery.self, from: Data(found.utf8))
        XCTAssertEqual(library.windowsSteam, ["/A/Steam.exe"])
        XCTAssertNil(library.managedSteam)
        let owned = #"{"version":1,"entries":[],"skipped":0,"truncated":false,"windows_steam":["/B/Steam.exe"],"managed_steam":true}"#
        XCTAssertEqual(try decoder.decode(Discovery.self, from: Data(owned.utf8)).managedSteam, true)
        XCTAssertTrue(library.entries.isEmpty)
    }

    func testDecodesLaunchersGogEntriesAndSteamAppId() throws {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let json = """
        {
          "version": 1,
          "entries": [
            {"kind":"steam","name":"Stardew Valley","detail":"Steam App ID 413150","path":"/steamapps/appmanifest_413150.acf","module_id":null,"icon_source":null},
            {"kind":"gog","name":"Example RPG","detail":"GOG Game 12345","path":"/gog/goggame-12345.info","module_id":null,"icon_source":"/gog/Game.exe"}
          ],
          "launchers": [
            {"id":"steam","name":"Steam","installed":true,"client_path":"/stores/steam/Steam.exe","store_root":"/stores/steam"},
            {"id":"gog-galaxy","name":"GOG Galaxy","installed":false,"client_path":null,"store_root":"/stores/gog-galaxy"}
          ],
          "skipped": 0,
          "truncated": false
        }
        """
        let decoded = try decoder.decode(Discovery.self, from: Data(json.utf8))
        XCTAssertEqual(decoded.entries.count, 2)
        XCTAssertEqual(decoded.entries[0].steamAppId, "413150")
        XCTAssertEqual(decoded.entries[1].kind, .gog)
        XCTAssertEqual(decoded.entries[1].gogGameId, "12345")
        XCTAssertEqual(decoded.launchers?.count, 2)
        XCTAssertEqual(decoded.launchers?[0].installed, true)
        XCTAssertEqual(decoded.launchers?[1].installed, false)
    }

    func testDecodesRuntimeStatusJson() throws {
        let json = """
        {
          "cellar_root": "/tmp/cellar",
          "bundles": [
            {"id":"cellar-wine-11.0","root":"/tmp/cellar/runtimes/cellar-wine-11.0","wine":"/tmp/cellar/runtimes/cellar-wine-11.0/bin/wine","supports_msync":true,"dxmt_root":null,"dxvk_root":null,"moltenvk":null}
          ],
          "graphics": {
            "dxmt_root": "/tmp/cellar/runtimes/dxmt",
            "dxvk_root": "/tmp/cellar/runtimes/dxvk",
            "app_bundled_runtime": "/Applications/PortCellar.app/Contents/SharedSupport/Runtime"
          },
          "local_d3dmetal": {"path":"/opt/gptk/lib","version":"3.0"},
          "previous_d3dmetal": {"path":"/opt/gptk2/lib"},
          "d3dmetal_release": {"major":3,"gptk":"3.x","min_macos":14,"rendering_verified":false,"note":"n"},
          "host_macos": 26,
          "runtime_update_available": true
        }
        """
        let status = try JSONDecoder().decode(RuntimeStatus.self, from: Data(json.utf8))
        XCTAssertEqual(status.cellarRoot, "/tmp/cellar")
        XCTAssertEqual(status.bundles.count, 1)
        XCTAssertEqual(status.bundles[0].supportsMsync, true)
        XCTAssertEqual(status.graphics?.dxmtRoot, "/tmp/cellar/runtimes/dxmt")
        XCTAssertEqual(status.graphics?.dxvkRoot, "/tmp/cellar/runtimes/dxvk")
        XCTAssertTrue(status.hasRuntimeBundle)
        XCTAssertTrue(status.hasGraphicsLayers)
        XCTAssertTrue(status.isRuntimeReady)
        XCTAssertEqual(status.localD3dmetal?.path, "/opt/gptk/lib")
        XCTAssertEqual(status.localD3dmetal?.version, "3.0")
        XCTAssertEqual(status.previousD3dmetal?.path, "/opt/gptk2/lib")
        XCTAssertNil(status.previousD3dmetal?.version)
        XCTAssertEqual(status.d3dmetalRelease?.renderingVerified, false)
        XCTAssertEqual(status.hostMacos, 26)
        XCTAssertEqual(status.runtimeUpdateAvailable, true)
    }

    func testDecodesUpdateCheckAndStagedUpdateJson() throws {
        let json = """
        {
          "check": {
            "current_version": "0.1.0-alpha.3",
            "latest_tag": "v0.1.0-alpha.4",
            "latest_version": "0.1.0-alpha.4",
            "update_available": true,
            "prerelease": true,
            "variant": "all-in-one",
            "asset_name": "PortCellar-v0.1.0-alpha.4-macos-all-in-one.zip",
            "download_url": "https://github.com/dotcom07/PortCellar/releases/download/v0.1.0-alpha.4/PortCellar-v0.1.0-alpha.4-macos-all-in-one.zip",
            "checksums_url": "https://github.com/dotcom07/PortCellar/releases/download/v0.1.0-alpha.4/SHA256SUMS.txt",
            "release_url": "https://github.com/dotcom07/PortCellar/releases/tag/v0.1.0-alpha.4",
            "release_notes": "Notes",
            "app_path": "/Applications/PortCellar.app",
            "in_place_supported": true
          },
          "stage_dir": "/tmp/stage",
          "staged_app": "/tmp/stage/unpacked/PortCellar.app",
          "target_app": "/Applications/PortCellar.app",
          "archive_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        }
        """
        let staged = try JSONDecoder().decode(StagedUpdate.self, from: Data(json.utf8))
        XCTAssertEqual(staged.check.latestTag, "v0.1.0-alpha.4")
        XCTAssertTrue(staged.check.updateAvailable)
        XCTAssertTrue(staged.check.inPlaceSupported)
        XCTAssertEqual(staged.targetApp, "/Applications/PortCellar.app")
    }

    func testReadsIconFromRenamedResourceSection() async throws {
        func le(_ value: Int, _ size: Int) -> [UInt8] { (0..<size).map { UInt8(value >> (8 * $0) & 255) } }
        func directory(_ entries: [(Int, Int)]) -> [UInt8] {
            var bytes = [UInt8](repeating: 0, count: 14)
            bytes += le(entries.count, 2)
            for entry in entries { bytes += le(entry.0, 4); bytes += le(entry.1, 4) }
            return bytes
        }
        let rva = 0x1000, sub = 0x8000_0000
        // A 16x16 32-bit icon: BITMAPINFOHEADER, pixels and mask.
        var pixels: [UInt8] = [40, 0, 0, 0, 16, 0, 0, 0, 32, 0, 0, 0, 1, 0, 32, 0]
        pixels += [UInt8](repeating: 0, count: 24)
        pixels += [UInt8](repeating: 255, count: 16 * 16 * 4)
        pixels += [UInt8](repeating: 0, count: 16 * 4)
        var group: [UInt8] = [0, 0, 1, 0, 1, 0, 16, 16, 0, 0, 1, 0, 32, 0]
        group += le(pixels.count, 4)
        group += le(1, 2)
        var resources = directory([(3, sub + 32), (14, sub + 88)])
        for data in [(176, pixels.count), (176 + pixels.count, group.count)] {
            let at = resources.count
            resources += directory([(1, sub + at + 24)])
            resources += directory([(1033, at + 48)])
            resources += le(rva + data.0, 4)
            resources += le(data.1, 4)
        }
        resources += [UInt8](repeating: 0, count: 176 - resources.count)
        resources += pixels
        resources += group

        var file = [UInt8](repeating: 0, count: 512)
        func put(_ at: Int, _ bytes: [UInt8]) { file.replaceSubrange(at..<at + bytes.count, with: bytes) }
        put(0, [77, 90])
        put(60, le(64, 4))
        put(64, [80, 69, 0, 0])
        put(70, le(1, 2))
        put(84, le(240, 2))
        put(88, le(0x20b, 2))
        put(88 + 128, le(rva, 4))
        put(328, Array(".link".utf8))
        put(340, le(rva, 4))
        put(344, le(resources.count, 4))
        put(348, le(512, 4))
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: url) }
        try Data(file + resources).write(to: url)
        // The reader refuses symlinks, and /var is one.
        let image = await GameIcon.thumbnail(at: "/private" + url.resolvingSymlinksInPath().path)
        XCTAssertNotNil(image)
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

    func testRealExecutablePathResolvesShimSiblingOnlyForUnwrappedExe() {
        XCTAssertEqual(
            GameIcon.realExecutablePath(for: "/prefix/EpicGamesLauncher.exe"),
            "/prefix/EpicGamesLauncher_real.exe"
        )
        XCTAssertEqual(
            GameIcon.realExecutablePath(for: "/prefix/Steam.EXE"),
            "/prefix/Steam_real.EXE"
        )
        XCTAssertNil(GameIcon.realExecutablePath(for: "/prefix/EpicGamesLauncher_real.exe"))
        XCTAssertNil(GameIcon.realExecutablePath(for: "/prefix/readme.txt"))
    }

    func testExecutableDiscoveryRanksDx11GameOverVulkanLauncherAndHelpers() throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("portcellar-exe-discovery-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: root.appendingPathComponent("bin"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("Launcher"), withIntermediateDirectories: true)

        func writeFile(_ rel: String, size: Int) throws {
            let url = root.appendingPathComponent(rel)
            try Data(repeating: 0, count: size).write(to: url)
        }
        try writeFile("Launcher/CrashReporter.exe", size: 510_000)
        try writeFile("Launcher/DriverVersionChecker.exe", size: 17_000)
        try writeFile("Launcher/LariLauncher.exe", size: 512_000)
        try writeFile("bin/game.exe", size: 2_500_000)
        try writeFile("bin/game_dx11.exe", size: 2_400_000)

        let gogInfo = """
        {
          "name": "Example RPG",
          "playTasks": [
            { "category": "launcher", "isPrimary": true, "name": "Example RPG", "path": "Launcher/LariLauncher.exe" },
            { "category": "game", "name": "DirectX 11", "path": "bin/game_dx11.exe" },
            { "category": "game", "name": "Vulkan", "path": "bin/game.exe" }
          ]
        }
        """
        try Data(gogInfo.utf8).write(to: root.appendingPathComponent("goggame-12345.info"))

        XCTAssertEqual(ExecutableDiscovery.suggestedGameName(for: root), "Example RPG")

        let candidates = ExecutableDiscovery.scan(in: root)
        XCTAssertEqual(candidates.first?.relativePath, "bin/game_dx11.exe")
        XCTAssertEqual(candidates.first?.isRecommended, true)
        XCTAssertEqual(candidates.first?.apiHint, "DirectX 11")
        XCTAssertEqual(candidates.first(where: { $0.relativePath == "Launcher/LariLauncher.exe" })?.role, .launcher)
        XCTAssertEqual(candidates.first(where: { $0.relativePath == "Launcher/CrashReporter.exe" })?.role, .helper)
        XCTAssertEqual(candidates.first(where: { $0.relativePath == "Launcher/DriverVersionChecker.exe" })?.role, .helper)
    }

    func testExecutableDiscoveryFindsUnrealShippingBinaryAndDecodesInstallationInfo() throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("portcellar-ue-discovery-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(
            at: root.appendingPathComponent("MyGame/Binaries/Win64"),
            withIntermediateDirectories: true
        )
        try FileManager.default.createDirectory(
            at: root.appendingPathComponent("Engine/Extras/Redist"),
            withIntermediateDirectories: true
        )
        try Data(repeating: 0, count: 600_000).write(
            to: root.appendingPathComponent("Engine/Extras/Redist/UEPrereqSetup_x64.exe")
        )
        try Data(repeating: 0, count: 3_000_000).write(
            to: root.appendingPathComponent("MyGame/Binaries/Win64/MyGame-Win64-Shipping.exe")
        )

        let candidates = ExecutableDiscovery.scan(in: root)
        XCTAssertEqual(candidates.first?.relativePath, "MyGame/Binaries/Win64/MyGame-Win64-Shipping.exe")
        XCTAssertEqual(candidates.first?.isRecommended, true)

        let json = """
        {
          "id": "bg3",
          "name": "Baldur's Gate 3",
          "root": "/Volumes/SSD/PortCellar/bg3",
          "windows_exe": "bin/bg3_dx11.exe",
          "game_dir": "/Volumes/SSD/PortCellar/bg3/stage/game",
          "source_root": "/Volumes/SSD/game/BG3",
          "backend": "auto",
          "effective_backend": "dxmt"
        }
        """
        let info = try JSONDecoder().decode(InstallationInfo.self, from: Data(json.utf8))
        XCTAssertEqual(info.windowsExe, "bin/bg3_dx11.exe")
        XCTAssertEqual(info.effectiveBackend, "dxmt")

        let drivesJson = """
        [
          { "drive": "E", "path": "/Volumes/SanDisk-SSD/SteamLibrary", "mounted": true }
        ]
        """
        let drives = try JSONDecoder().decode([SteamLibraryDrive].self, from: Data(drivesJson.utf8))
        XCTAssertEqual(drives.count, 1)
        XCTAssertEqual(drives[0].windowsRoot, "E:\\")
        XCTAssertTrue(drives[0].mounted)
    }
}
