// Draws the app icon: one knob from the rack on a dark rack panel.
// Run: swift packaging/make-icon.swift <output.png> [size]
// scripts/make-icon.sh turns the PNG into packaging/AppIcon.icns.
import AppKit

let args = CommandLine.arguments
let out = args.count > 1 ? args[1] : "icon.png"
let size = args.count > 2 ? Int(args[2])! : 1024

func rgb(_ hex: UInt32, _ a: CGFloat = 1) -> CGColor {
    CGColor(red: CGFloat((hex >> 16) & 0xff) / 255, green: CGFloat((hex >> 8) & 0xff) / 255,
            blue: CGFloat(hex & 0xff) / 255, alpha: a)
}

let space = CGColorSpace(name: CGColorSpace.sRGB)!
let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                    space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
// Draw on a 1024 grid; y grows upwards.
let k = CGFloat(size) / 1024
ctx.scaleBy(x: k, y: k)

// Body: the macOS icon grid puts an 824 pt rounded square in the 1024 canvas.
let body = CGRect(x: 100, y: 100, width: 824, height: 824)
let bodyPath = CGPath(roundedRect: body, cornerWidth: 185, cornerHeight: 185, transform: nil)
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -10), blur: 24, color: rgb(0x000000, 0.45))
ctx.addPath(bodyPath); ctx.setFillColor(rgb(0x1c1a18)); ctx.fillPath()
ctx.restoreGState()

ctx.saveGState()
ctx.addPath(bodyPath); ctx.clip()
let panel = CGGradient(colorsSpace: space, colors: [rgb(0x3a3530), rgb(0x1a1816)] as CFArray, locations: [0, 1])!
ctx.drawLinearGradient(panel, start: CGPoint(x: 512, y: 924), end: CGPoint(x: 512, y: 100), options: [])
// A thin light edge at the top, like the rack units.
ctx.addPath(CGPath(roundedRect: body.insetBy(dx: 3, dy: 3), cornerWidth: 182, cornerHeight: 182, transform: nil))
ctx.setStrokeColor(rgb(0xffffff, 0.10)); ctx.setLineWidth(6); ctx.strokePath()
ctx.restoreGState()

let c = CGPoint(x: 512, y: 496)
// Angle 0 points up; positive turns clockwise, like the knobs in the rack.
func point(_ deg: CGFloat, _ r: CGFloat) -> CGPoint {
    let a = deg * .pi / 180
    return CGPoint(x: c.x + r * sin(a), y: c.y + r * cos(a))
}

// Scale ticks from -135° to +135°.
ctx.setLineCap(.round)
for i in 0...10 {
    let d = -135 + CGFloat(i) * 27
    ctx.move(to: point(d, 282)); ctx.addLine(to: point(d, 310))
    ctx.setStrokeColor(rgb(0xe9dfc8, i % 5 == 0 ? 0.85 : 0.5)); ctx.setLineWidth(i % 5 == 0 ? 14 : 10)
    ctx.strokePath()
}

// Amber value arc, from the start of the scale to the pointer.
let value: CGFloat = 45
let arc = CGMutablePath()
for i in 0...90 {
    let d = -135 + (value + 135) * CGFloat(i) / 90
    i == 0 ? arc.move(to: point(d, 342)) : arc.addLine(to: point(d, 342))
}
ctx.addPath(arc); ctx.setStrokeColor(rgb(0xf0b75a)); ctx.setLineWidth(24); ctx.strokePath()

// Knob: dark skirt, then the cap with a soft top-left highlight.
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -18), blur: 30, color: rgb(0x000000, 0.7))
ctx.addEllipse(in: CGRect(x: c.x - 238, y: c.y - 238, width: 476, height: 476))
ctx.setFillColor(rgb(0x0e0d0c)); ctx.fillPath()
ctx.restoreGState()

ctx.saveGState()
ctx.addEllipse(in: CGRect(x: c.x - 214, y: c.y - 214, width: 428, height: 428)); ctx.clip()
let cap = CGGradient(colorsSpace: space, colors: [rgb(0x625c55), rgb(0x2a2724), rgb(0x161412)] as CFArray,
                     locations: [0, 0.55, 1])!
ctx.drawRadialGradient(cap, startCenter: CGPoint(x: c.x - 72, y: c.y + 90), startRadius: 0,
                       endCenter: c, endRadius: 228, options: [.drawsAfterEndLocation])
ctx.restoreGState()
ctx.addEllipse(in: CGRect(x: c.x - 214, y: c.y - 214, width: 428, height: 428))
ctx.setStrokeColor(rgb(0xffffff, 0.12)); ctx.setLineWidth(4); ctx.strokePath()

// Cream pointer.
ctx.move(to: point(value, 62)); ctx.addLine(to: point(value, 182))
ctx.setStrokeColor(rgb(0xf2e7cf)); ctx.setLineWidth(30); ctx.strokePath()

let img = ctx.makeImage()!
let rep = NSBitmapImageRep(cgImage: img)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: out))
