import SwiftUI

extension Notification.Name {
    static let portcellarCheckForUpdates = Notification.Name("org.portcellar.checkForUpdates")
}

@main
struct PortCellarApp: App {
    var body: some Scene {
        Window("Cellar", id: "library") {
            LibraryView(developer: false)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 580, height: 430)
        .commands {
            CommandGroup(replacing: .newItem) {}
            CommandGroup(after: .appInfo) {
                Button("Check for Updates…") {
                    NotificationCenter.default.post(name: .portcellarCheckForUpdates, object: nil)
                }
            }
        }

        Settings {
            TabView {
                GraphicsBackendsView()
                    .tabItem { Label("Runtime", systemImage: "cpu") }
                LibraryView(developer: true)
                    .padding(.vertical, 16)
                    .tabItem { Label("Developer", systemImage: "hammer") }
            }
            .frame(width: 620, height: 520)
        }
    }
}
