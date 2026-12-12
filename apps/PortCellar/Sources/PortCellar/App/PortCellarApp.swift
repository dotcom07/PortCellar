import SwiftUI

@main
struct PortCellarApp: App {
    var body: some Scene {
        Window("Cellar", id: "library") {
            LibraryView(developer: false)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 580, height: 430)
        .commands { CommandGroup(replacing: .newItem) {} }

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
