import SwiftUI

struct EntryRow: View {
    let entry: Discovery.Entry
    let developer: Bool
    @State private var icon: CGImage?

    var body: some View {
        HStack(spacing: 14) {
            if developer {
                Image(systemName: entry.kind == .profile ? "slider.horizontal.3" : "shippingbox")
                    .foregroundStyle(.secondary)
            } else {
                Group {
                    if let icon {
                        Image(decorative: icon, scale: 2).resizable().scaledToFit()
                    } else {
                        RoundedRectangle(cornerRadius: 12)
                            .fill(Color.indigo.gradient)
                            .overlay(Text(String(entry.name.prefix(1)).uppercased())
                                .font(.title.bold()).foregroundStyle(.white))
                    }
                }
                .frame(width: 52, height: 52)
                .clipShape(.rect(cornerRadius: 12))
                .accessibilityHidden(true)
                .task(id: entry.iconSource) {
                    icon = nil
                    if let path = entry.iconSource {
                        let image = await GameIcon.thumbnail(at: path)
                        if !Task.isCancelled { icon = image }
                    }
                }
            }
            VStack(alignment: .leading, spacing: 4) {
                Text(entry.name).font(.system(size: developer ? 14 : 16, weight: .medium))
                if developer {
                    Text(entry.detail).font(.callout).foregroundStyle(.secondary)
                    Text(entry.path).font(.caption).foregroundStyle(.secondary)
                        .truncationMode(.middle).textSelection(.enabled)
                } else if entry.kind != .managed {
                    Text(entry.kind == .steam ? "Steam" : entry.kind == .shortcut ? "Shortcut" : "Windows app")
                        .foregroundStyle(.secondary)
                }
            }
            .lineLimit(1)
            Spacer()
            Button("Show in Finder", systemImage: "folder") {
                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: entry.path)])
            }
            .labelStyle(.iconOnly).buttonStyle(.borderless).help("Show in Finder")
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 8)
        .contentShape(Rectangle())
        .help(developer ? entry.path : entry.name)
    }
}
