import SwiftUI
import UniformTypeIdentifiers

struct ExecutablePickerSection: View {
    let baseDirectory: URL?
    let candidates: [ExecutableCandidate]
    let scanning: Bool
    var currentPath: String? = nil
    @Binding var selectedPath: String
    @State private var showHelpers = false

    private var primaryCandidates: [ExecutableCandidate] {
        candidates.filter { $0.role != .helper }
    }

    private var helperCandidates: [ExecutableCandidate] {
        candidates.filter { $0.role == .helper }
    }

    private var normalizedSelected: String {
        selectedPath.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "\\", with: "/")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if scanning {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("Scanning folder for Windows executables…")
                        .font(.callout).foregroundStyle(.secondary)
                }
                .padding(.vertical, 4)
            } else if !candidates.isEmpty {
                let displayed = primaryCandidates.isEmpty ? candidates : primaryCandidates
                if displayed.count > 4 {
                    ScrollView {
                        VStack(spacing: 4) {
                            ForEach(displayed) { candidate in
                                candidateRow(candidate)
                            }
                        }
                    }
                    .frame(height: 185)
                } else {
                    VStack(spacing: 4) {
                        ForEach(displayed) { candidate in
                            candidateRow(candidate)
                        }
                    }
                }
                if !primaryCandidates.isEmpty && !helperCandidates.isEmpty {
                    DisclosureGroup(isExpanded: $showHelpers) {
                        VStack(spacing: 4) {
                            ForEach(helperCandidates) { candidate in
                                candidateRow(candidate)
                            }
                        }
                        .padding(.top, 4)
                    } label: {
                        Text("Show \(helperCandidates.count) helper tool\(helperCandidates.count == 1 ? "" : "s")")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            } else if baseDirectory != nil {
                Text("No .exe files found automatically. Enter a relative path or browse inside the game folder.")
                    .font(.caption).foregroundStyle(.secondary)
            }

            HStack(spacing: 8) {
                TextField("Relative Executable (e.g. bin/Game.exe)", text: $selectedPath)
                    .textFieldStyle(.roundedBorder)
                if baseDirectory != nil {
                    Button("Browse…", action: browseExecutable)
                }
            }
        }
    }

    @ViewBuilder
    private func candidateRow(_ candidate: ExecutableCandidate) -> some View {
        let isSelected = normalizedSelected.caseInsensitiveCompare(candidate.relativePath) == .orderedSame
        let isCurrent = currentPath.map {
            $0.replacingOccurrences(of: "\\", with: "/").caseInsensitiveCompare(candidate.relativePath) == .orderedSame
        } ?? false

        Button {
            selectedPath = candidate.relativePath
        } label: {
            HStack(spacing: 8) {
                Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(isSelected ? Color.accentColor : Color.secondary)
                VStack(alignment: .leading, spacing: 2) {
                    Text(candidate.relativePath)
                        .font(.system(.callout, design: .monospaced))
                        .foregroundStyle(.primary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    HStack(spacing: 6) {
                        if candidate.isRecommended {
                            badge("Recommended", tint: .accentColor)
                        }
                        if isCurrent {
                            badge("Current", tint: .green)
                        }
                        if let api = candidate.apiHint {
                            badge(api, tint: api == "DirectX 11" ? .blue : .secondary)
                        }
                        if let role = candidate.roleBadge {
                            badge(role, tint: .orange)
                        }
                        Text(candidate.formattedSize)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                }
                Spacer()
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .background(
                RoundedRectangle(cornerRadius: 7)
                    .fill(isSelected ? Color.accentColor.opacity(0.12) : Color.secondary.opacity(0.06))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 7)
                    .strokeBorder(isSelected ? Color.accentColor.opacity(0.5) : Color.clear, lineWidth: 1)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func badge(_ text: String, tint: Color) -> some View {
        Text(text)
            .font(.caption2.weight(.medium))
            .padding(.horizontal, 6)
            .padding(.vertical, 1)
            .background(tint.opacity(0.15), in: Capsule())
            .foregroundStyle(tint)
    }

    private func browseExecutable() {
        guard let base = baseDirectory else { return }
        let panel = NSOpenPanel()
        panel.directoryURL = base
        panel.canChooseDirectories = false
        panel.canChooseFiles = true
        panel.allowedContentTypes = [UTType(filenameExtension: "exe") ?? .data]
        panel.prompt = "Select Executable"
        if panel.runModal() == .OK, let url = panel.url,
           let relative = ExecutableDiscovery.relativePath(of: url, inside: base) {
            selectedPath = relative
        }
    }
}
