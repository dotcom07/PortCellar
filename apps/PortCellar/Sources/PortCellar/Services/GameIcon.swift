import Foundation
import ImageIO

/// Read the first Windows icon group without loading the program or resolving shortcuts.
enum GameIcon {
    /// When a launcher executable is wrapped by PortCellar's Shim, the original
    /// signed binary (with its embedded `.rsrc` icon) sits alongside it as `*_real.exe`.
    static func realExecutablePath(for path: String) -> String? {
        let url = URL(fileURLWithPath: path)
        let ext = url.pathExtension
        guard ext.lowercased() == "exe" else { return nil }
        let stem = url.deletingPathExtension().lastPathComponent
        guard !stem.lowercased().hasSuffix("_real") else { return nil }
        return url.deletingLastPathComponent()
            .appendingPathComponent("\(stem)_real.\(ext)")
            .path
    }

    static func launcherThumbnail(at path: String) async -> CGImage? {
        if let image = await thumbnail(at: path) {
            return image
        }
        if let realPath = realExecutablePath(for: path) {
            return await thumbnail(at: realPath)
        }
        return nil
    }

    static func thumbnail(at path: String) async -> CGImage? {
        let fd = open(path, O_RDONLY | O_NOFOLLOW_ANY | O_NONBLOCK)
        guard fd >= 0 else { return nil }
        defer { close(fd) }
        var info = stat()
        guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG else { return nil }

        func read(_ offset: Int, _ size: Int) -> [UInt8]? {
            var bytes = [UInt8](repeating: 0, count: size)
            return pread(fd, &bytes, size, off_t(offset)) == size ? bytes : nil
        }

        guard let dos = read(0, 64), dos.starts(with: [77, 90]) else { return nil }
        let pe = dos.dword(60)
        guard let header = read(pe, 24), header.starts(with: [80, 69, 0, 0]) else { return nil }
        // Packers rename .rsrc, so find the resources through their data directory.
        guard let magic = read(pe + 24, 2)?.word(0),
              let directory = read(pe + 24 + (magic == 0x20b ? 128 : 112), 8) else { return nil }
        let rva = directory.dword(0)
        let sections = pe + 24 + header.word(20)
        for i in 0..<min(96, header.word(6)) {
            guard let section = read(sections + 40 * i, 40) else { return nil }
            let skipped = rva - section.dword(12), size = section.dword(16) - skipped
            guard rva > 0, skipped >= 0, size > 0 else { continue }
            let start = section.dword(20) + skipped
            func resource(_ offset: Int, _ count: Int) -> [UInt8]? {
                guard offset >= 0, offset + count <= size else { return nil }
                return read(start + offset, count)
            }
            // Resource directories are indexed by type, identifier and language.
            func child(_ offset: Int, _ id: Int? = nil) -> Int? {
                guard let table = resource(offset, 16) else { return nil }
                let count = min(4096, table.word(12) + table.word(14))
                guard let entries = resource(offset + 16, count * 8) else { return nil }
                for index in 0..<count where id == nil || entries.dword(index * 8) == id {
                    return entries.dword(index * 8 + 4) & 0x7fff_ffff
                }
                return nil
            }
            func data(_ type: Int, _ id: Int?) -> [UInt8]? {
                guard let directory = child(0, type), let languages = child(directory, id),
                      let leaf = child(languages), let entry = resource(leaf, 16),
                      entry.dword(4) <= 512 * 1024 else { return nil }
                return resource(entry.dword(0) - rva, entry.dword(4))
            }
            guard let group = data(14, nil), group.count >= 6, group.word(2) == 1,
                  group.count >= 6 + 14 * group.word(4) else { return nil }
            let offsets = (0..<group.word(4)).map { 6 + 14 * $0 }
            func distance(_ offset: Int) -> Int {
                abs((group[offset] == 0 ? 256 : Int(group[offset])) - 128)
            }
            guard let best = offsets.min(by: { distance($0) < distance($1) }),
                  let pixels = data(3, group.word(best + 12)),
                  pixels.count == group.dword(best + 8) else { return nil }
            // Replace the resource ID with an ICO file offset for ImageIO.
            var ico = Data([0, 0, 1, 0, 1, 0])
            ico.append(contentsOf: group[best..<best + 12])
            ico.append(contentsOf: [22, 0, 0, 0])
            ico.append(contentsOf: pixels)
            guard let source = CGImageSourceCreateWithData(ico as CFData, nil) else { return nil }
            return CGImageSourceCreateThumbnailAtIndex(source, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceThumbnailMaxPixelSize: 128
            ] as CFDictionary)
        }
        return nil
    }
}

private extension Array where Element == UInt8 {
    func word(_ i: Int) -> Int { Int(self[i]) | Int(self[i + 1]) << 8 }
    func dword(_ i: Int) -> Int { word(i) | word(i + 2) << 16 }
}
