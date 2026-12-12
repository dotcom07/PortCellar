import AppKit

// Generate the development bundle's icon at native and Retina sizes.
let output = URL(fileURLWithPath: CommandLine.arguments[1])
for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = size * scale
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)!
        let factor = CGFloat(pixels) / 100
        NSGraphicsContext.current!.cgContext.scaleBy(x: factor, y: factor)
        let tile = NSBezierPath(roundedRect: NSRect(x: 9, y: 9, width: 82, height: 82),
                                xRadius: 19, yRadius: 19)
        NSGradient(starting: NSColor(srgbRed: 0.49, green: 0.43, blue: 1, alpha: 1),
                   ending: NSColor(srgbRed: 0.19, green: 0.14, blue: 0.70, alpha: 1))!
            .draw(in: tile, angle: -70)
        for (y, opacity) in [(38.0, 0.50), (48.0, 0.80), (58.0, 1.0)] {
            let layer = NSBezierPath()
            layer.move(to: NSPoint(x: 26, y: y))
            layer.line(to: NSPoint(x: 50, y: y - 12))
            layer.line(to: NSPoint(x: 74, y: y))
            if y == 58 {
                layer.line(to: NSPoint(x: 50, y: y + 12))
                layer.close()
            }
            layer.lineWidth = 5
            layer.lineCapStyle = .round
            layer.lineJoinStyle = .round
            NSColor.white.withAlphaComponent(opacity).set()
            layer.stroke()
            if y == 58 { layer.fill() }
        }
        NSGraphicsContext.restoreGraphicsState()
        let name = "icon_\(size)x\(size)\(scale == 2 ? "@2x" : "").png"
        try bitmap.representation(using: .png, properties: [:])!.write(to: output.appendingPathComponent(name))
    }
}
