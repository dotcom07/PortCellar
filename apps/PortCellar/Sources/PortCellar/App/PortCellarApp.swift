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
            LibraryView(developer: true)
                .frame(width: 620, height: 480).padding(.vertical, 16)
        }
    }
}
