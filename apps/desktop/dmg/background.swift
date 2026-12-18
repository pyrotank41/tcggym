// Draws the Mac disk image window background at 1x and 2x in the site's light colours.
// The layout matches settings.py: a 660 x 400 window, the app at (170, 180), Applications at (490, 180).
// Run from this folder: swift background.swift
import AppKit

let width = 660.0, height = 400.0
let ink = NSColor(srgbRed: 0x23 / 255, green: 0x1d / 255, blue: 0x37 / 255, alpha: 1)
let muted = NSColor(srgbRed: 0x57 / 255, green: 0x51 / 255, blue: 0x6b / 255, alpha: 1)
let accent = NSColor(srgbRed: 0x64 / 255, green: 0x40 / 255, blue: 0xc9 / 255, alpha: 1)
let pink = NSColor(srgbRed: 0xde / 255, green: 0x69 / 255, blue: 0xad / 255, alpha: 1)
let top = NSColor(srgbRed: 0xfc / 255, green: 0xfb / 255, blue: 0xff / 255, alpha: 1)
let bottom = NSColor(srgbRed: 0xeb / 255, green: 0xe4 / 255, blue: 0xff / 255, alpha: 1)

func draw(scale: Double, to path: String) {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: Int(width * scale), pixelsHigh: Int(height * scale),
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    rep.size = NSSize(width: width, height: height)
    let context = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = context
    // Flip so y grows downwards, like Finder's icon positions.
    let flip = NSAffineTransform()
    flip.translateX(by: 0, yBy: height)
    flip.scaleX(by: 1, yBy: -1)
    flip.concat()

    NSGradient(starting: top, ending: bottom)!.draw(in: NSRect(x: 0, y: 0, width: width, height: height), angle: 90)

    // A thin pink and lavender band along the top edge.
    accent.withAlphaComponent(0.85).setFill()
    NSRect(x: 0, y: 0, width: width, height: 5).fill()
    pink.setFill()
    NSRect(x: width * 0.62, y: 0, width: width * 0.38, height: 5).fill()

    // The arrow from the app to Applications, between the two icons.
    let y = 180.0
    let shaft = NSBezierPath()
    shaft.move(to: NSPoint(x: 262, y: y))
    shaft.line(to: NSPoint(x: 386, y: y))
    shaft.lineWidth = 7
    shaft.lineCapStyle = .round
    accent.setStroke()
    shaft.stroke()
    let head = NSBezierPath()
    head.move(to: NSPoint(x: 402, y: y))
    head.line(to: NSPoint(x: 380, y: y - 16))
    head.line(to: NSPoint(x: 380, y: y + 16))
    head.close()
    head.lineJoinStyle = .round
    head.lineWidth = 4
    accent.setFill()
    head.fill()
    head.stroke()

    func text(_ string: String, size: Double, weight: NSFont.Weight, color: NSColor, y: Double) {
        let style = NSMutableParagraphStyle()
        style.alignment = .center
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: size, weight: weight),
            .foregroundColor: color,
            .paragraphStyle: style,
        ]
        // Text draws upright in an unflipped context, so undo the flip around the line.
        NSGraphicsContext.saveGraphicsState()
        let unflip = NSAffineTransform()
        unflip.translateX(by: 0, yBy: y)
        unflip.scaleX(by: 1, yBy: -1)
        unflip.concat()
        NSAttributedString(string: string, attributes: attributes)
            .draw(in: NSRect(x: 0, y: -size * 1.4, width: width, height: size * 1.6))
        NSGraphicsContext.restoreGraphicsState()
    }
    text("Install TCGgym", size: 22, weight: .bold, color: ink, y: 54)
    text("Drag the app onto the Applications folder.", size: 14, weight: .regular, color: muted, y: 318)
    text("Then open it from your Applications folder.", size: 14, weight: .regular, color: muted, y: 340)

    NSGraphicsContext.restoreGraphicsState()
    try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: path))
}

draw(scale: 1, to: "background.png")
draw(scale: 2, to: "background@2x.png")
