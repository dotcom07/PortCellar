import SwiftUI

struct EntryRow: View {
    let entry: Discovery.Entry
    let developer: Bool
    var busyLabel: String? = nil
    var onPlay: (() -> Void)? = nil
    var onInspectCompat: (() -> Void)? = nil
    var onChangeBackend: ((String) -> Void)? = nil
    var onChangeExecutable: (() -> Void)? = nil
    var onDelete: ((Bool) -> Void)? = nil
    @State private var icon: CGImage?
    @State private var confirmingDelete = false

    private var subtitle: String {
        switch entry.kind {
        case .steam: return "Steam"
        case .gog: return "GOG"
        case .shortcut: return "Shortcut"
        case .managed: return entry.isGenericManaged ? "Cellar container" : "Cellar module"
        case .executable: return "Windows app"
        case .profile: return entry.detail
        }
    }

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
                } else {
                    Text(subtitle).foregroundStyle(.secondary)
                }
            }
            .lineLimit(1)
            Spacer()
            if let busyLabel {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text(busyLabel)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            } else {
                if !developer, let onPlay {
                    Button("Play", action: onPlay)
                        .buttonStyle(.borderedProminent)
                }
                if let onInspectCompat {
                    Button("Compatibility Info", systemImage: "info.circle", action: onInspectCompat)
                        .labelStyle(.iconOnly).buttonStyle(.borderless)
                        .help("View open-source compatibility notes & fixes")
                }
                if entry.kind == .managed && (onChangeBackend != nil || onChangeExecutable != nil || onDelete != nil) {
                    Menu {
                        if let onChangeBackend {
                            Menu("Graphics Backend") {
                                Button("Auto") { onChangeBackend("auto") }
                                Button("WineD3D") { onChangeBackend("wined3d") }
                                Button("DXMT") { onChangeBackend("dxmt") }
                                Button("DXVK") { onChangeBackend("dxvk") }
                                Button("D3DMetal") { onChangeBackend("d3dmetal") }
                            }
                        }
                        if let onChangeExecutable {
                            Button("Change Executable…", systemImage: "arrow.triangle.swap", action: onChangeExecutable)
                        }
                        Button("Show in Finder", systemImage: "folder") {
                            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: entry.path)])
                        }
                        if onDelete != nil {
                            Divider()
                            Button("Delete from Cellar…", systemImage: "trash", role: .destructive) {
                                confirmingDelete = true
                            }
                        }
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .menuStyle(.borderlessButton)
                    .frame(width: 24)
                    .confirmationDialog("Delete \(entry.name)?", isPresented: $confirmingDelete) {
                        Button("Back Up Saves & Delete", role: .destructive) {
                            onDelete?(true)
                        }
                        Button("Delete Everything", role: .destructive) {
                            onDelete?(false)
                        }
                        Button("Cancel", role: .cancel) {}
                    } message: {
                        Text("This stops Wine and removes PortCellar's copy of the game. If you deleted the original folder, this copy is the last one. A folder that was moved here goes back to where it was.")
                    }
                } else {
                    Button("Show in Finder", systemImage: "folder") {
                        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: entry.path)])
                    }
                    .labelStyle(.iconOnly).buttonStyle(.borderless).help("Show in Finder")
                }
            }
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 8)
        .contentShape(Rectangle())
        .help(developer ? entry.path : entry.name)
    }
}
