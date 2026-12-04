// Draws the pictures of the macOS icon from the drawings of the logo.
// Usage: swift scripts/make-icon.swift <logo.svg> <small logo.svg> <iconset folder>
import AppKit

let arguments = Array(CommandLine.arguments.dropFirst())
guard arguments.count == 3,
      let full = NSImage(contentsOfFile: arguments[0]),
      let small = NSImage(contentsOfFile: arguments[1])
else {
    fputs("usage: make-icon.swift <logo.svg> <small logo.svg> <iconset folder>\n", stderr)
    exit(2)
}
let folder = URL(fileURLWithPath: arguments[2])

/// A rounded plate in the margin macOS leaves around icons, the logo on it.
func draw(_ logo: NSImage, pixels: Int, padding: CGFloat) -> Data {
    let bitmap = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
    let side = CGFloat(pixels)
    let margin = side * 100 / 1024
    let plate = NSRect(x: margin, y: margin, width: side - 2 * margin, height: side - 2 * margin)
    // Graphite, the background of the application: #17191F.
    NSColor(srgbRed: 23 / 255, green: 25 / 255, blue: 31 / 255, alpha: 1).setFill()
    NSBezierPath(roundedRect: plate, xRadius: plate.width * 0.2237, yRadius: plate.width * 0.2237)
        .fill()
    let inner = plate.insetBy(dx: plate.width * padding, dy: plate.width * padding)
    logo.draw(
        in: inner, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true,
        hints: [.interpolation: NSImageInterpolation.high.rawValue])
    NSGraphicsContext.restoreGraphicsState()
    return bitmap.representation(using: .png, properties: [:])!
}

for points in [16, 32, 128, 256, 512] {
    // The prompt cannot be read at the smallest sizes: the ribbon alone then,
    // drawn larger.
    let tiny = points <= 32
    for scale in [1, 2] {
        let name = "icon_\(points)x\(points)\(scale == 2 ? "@2x" : "").png"
        let picture = draw(tiny ? small : full, pixels: points * scale, padding: tiny ? 0.03 : 0.07)
        try picture.write(to: folder.appendingPathComponent(name))
    }
}
