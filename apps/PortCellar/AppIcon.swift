import AppKit

// Adapt the site's pixel bottle for the game library.
func color(_ rgb: Int) -> NSColor {
    NSColor(srgbRed: CGFloat(rgb >> 16) / 255, green: CGFloat(rgb >> 8 & 255) / 255,
            blue: CGFloat(rgb & 255) / 255, alpha: 1)
}

func drawIcon(pixels: Int) {
    let context = NSGraphicsContext.current!.cgContext
    let scale = CGFloat(pixels) / 32
    context.scaleBy(x: scale, y: scale)
    let tile = NSBezierPath(roundedRect: NSRect(x: 3, y: 3, width: 26, height: 26),
                            xRadius: 6, yRadius: 6)
    context.saveGState()
    context.setShadow(offset: CGSize(width: 0, height: -0.6 * scale),
                      blur: scale, color: NSColor.black.withAlphaComponent(0.32).cgColor)
    color(0x450f16).setFill()
    tile.fill()
    context.restoreGState()
    NSGradient(colors: [color(0x9c193b), color(0x57091f), color(0x240614)])!
        .draw(in: tile, angle: -63)
    context.saveGState()
    tile.addClip()
    func glow(_ x: CGFloat, _ y: CGFloat, _ radius: CGFloat, _ rgb: Int, _ alpha: CGFloat) {
        let center = NSPoint(x: x, y: y)
        NSGradient(starting: color(rgb).withAlphaComponent(alpha),
                   ending: color(rgb).withAlphaComponent(0))!
            .draw(fromCenter: center, radius: 0, toCenter: center, radius: radius, options: [])
    }
    glow(23, 2, 14, 0xff263e, 0.82)
    glow(4, 24, 10, 0xff775e, 0.52)
    glow(16, 14, 10, 0x21000e, 0.9)
    if pixels >= 64 {
        // A broad curved reflection and a narrow refracted rim.
        let reflection = NSBezierPath(ovalIn: NSRect(x: -24, y: 13, width: 56, height: 43))
        NSGradient(starting: NSColor.white.withAlphaComponent(0.19),
                   ending: NSColor.white.withAlphaComponent(0))!
            .draw(in: reflection, angle: 58)
        tile.lineWidth = 1.15
        color(0xffb19b).withAlphaComponent(0.13).setStroke()
        tile.stroke()
        context.setLineWidth(0.4)
        context.addPath(tile.cgPath)
        context.replacePathWithStrokedPath()
        context.clip()
        NSGradient(colors: [NSColor.white, color(0xff9e90).withAlphaComponent(0.12),
                            color(0xffeaca).withAlphaComponent(0.84)])!
            .draw(in: tile.bounds, angle: -58)
    }
    context.restoreGState()

    // Use a top-left grid with whole pixel edges even in the smallest representation.
    context.translateBy(x: 0, y: 32)
    context.scaleBy(x: 1, y: -1)
    func block(_ x: Int, _ y: Int, _ w: Int, _ h: Int, _ rgb: Int) {
        color(rgb).setFill()
        NSRect(x: x, y: y, width: w, height: h).fill()
    }
    let cream = 0xffe8b8
    if pixels == 16 {
        block(14, 6, 4, 4, 0xffba53)
        block(12, 10, 8, 2, cream)
        block(10, 12, 12, 14, cream)
        block(12, 16, 8, 4, 0x570e22)
        block(12, 20, 2, 2, 0x570e22)
        block(18, 20, 2, 2, 0x570e22)
        return
    }

    // Stepped shoulders, warm glass edges and a foil seal.
    let bottle = NSBezierPath()
    bottle.move(to: NSPoint(x: 14, y: 8))
    for (x, y) in [(18,8), (18,11), (20,11), (20,12), (21,12), (21,13),
                   (22,13), (22,25), (21,25), (21,26), (11,26), (11,25),
                   (10,25), (10,13), (11,13), (11,12), (12,12), (12,11), (14,11)] {
        bottle.line(to: NSPoint(x: x, y: y))
    }
    bottle.close()
    context.saveGState()
    context.setShadow(offset: CGSize(width: 0, height: -scale), blur: 1.5 * scale,
                      color: color(0x23000c).withAlphaComponent(0.75).cgColor)
    color(0xa41936).setFill()
    bottle.fill()
    context.restoreGState()
    NSGradient(colors: [color(0xffaf85), color(0xea354a), color(0x9c112d),
                        color(0x650b21), color(0xff9076)])!.draw(in: bottle, angle: 0)
    if pixels >= 64 {
        bottle.lineWidth = 0.16
        color(0xffd8ac).withAlphaComponent(0.68).setStroke()
        bottle.stroke()
    }
    block(11, 25, 10, 1, 0xff965f)
    block(14, 9, 1, 2, 0xffcca2)
    block(12, 11, 2, 1, 0xffcca2)
    block(11, 12, 1, 2, 0xfff1cc)
    block(13, 6, 6, 2, 0xffb648)
    block(13, 6, 6, 1, 0xffdf87)
    block(14, 6, 1, 2, 0xfff2bc)
    block(14, 8, 4, 1, 0xb74c27)
    let label = NSRect(x: 10, y: 14, width: 12, height: 9)
    NSGradient(colors: [color(0xffcb90), color(0xfff5d6), color(cream),
                        color(0xffd49a), color(0xeaa06a)])!.draw(in: label, angle: 0)

    // Controller silhouette, D-pad and two face buttons.
    let shell = 0x460d20
    block(12, 16, 8, 4, shell)
    block(11, 17, 10, 3, shell)
    block(11, 20, 3, 1, shell)
    block(18, 20, 3, 1, shell)
    block(11, 21, 2, 1, shell)
    block(19, 21, 2, 1, shell)
    if pixels >= 64 {
        color(cream).setFill()
        NSRect(x: 12, y: 17.5, width: 3, height: 1).fill()
        NSRect(x: 13, y: 16.5, width: 1, height: 3).fill()
    } else {
        block(12, 18, 3, 1, cream)
        block(13, 17, 1, 3, cream)
    }
    block(17, 18, 1, 1, 0xff6261)
    block(18, 17, 1, 1, 0xffca54)
    for (x, y) in [(9, 10), (24, 18)] {
        block(x - 1, y, 3, 1, 0xffbd58)
        block(x, y - 1, 1, 3, 0xffe09b)
    }
}

let output = URL(fileURLWithPath: CommandLine.arguments[1])
for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = size * scale
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)!
        drawIcon(pixels: pixels)
        NSGraphicsContext.restoreGraphicsState()
        let name = "icon_\(size)x\(size)\(scale == 2 ? "@2x" : "").png"
        try bitmap.representation(using: .png, properties: [:])!.write(to: output.appendingPathComponent(name))
    }
}
