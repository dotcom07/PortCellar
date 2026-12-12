// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "PortCellar",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(name: "PortCellar"),
        .testTarget(name: "PortCellarTests", dependencies: ["PortCellar"])
    ]
)
