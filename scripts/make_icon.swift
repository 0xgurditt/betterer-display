// Renders resources/AppIcon.icns (and docs/icon.png).
// Run from the repo root: swift scripts/make_icon.swift
import AppKit

let canvas: CGFloat = 1024

func color(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(srgbRed: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255, alpha: alpha)
}

/// Continuous-corner "squircle" (superellipse) like modern macOS icons.
func squircle(_ rect: CGRect, exponent n: CGFloat = 5) -> CGPath {
    let path = CGMutablePath()
    let a = rect.width / 2, b = rect.height / 2
    let cx = rect.midX, cy = rect.midY
    let steps = 720
    for i in 0...steps {
        let t = CGFloat(i) / CGFloat(steps) * 2 * .pi
        let ct = cos(t), st = sin(t)
        let x = cx + a * copysign(pow(abs(ct), 2 / n), ct)
        let y = cy + b * copysign(pow(abs(st), 2 / n), st)
        if i == 0 { path.move(to: CGPoint(x: x, y: y)) } else { path.addLine(to: CGPoint(x: x, y: y)) }
    }
    path.closeSubpath()
    return path
}

func linear(_ ctx: CGContext, _ colors: [CGColor], _ locations: [CGFloat], from: CGPoint, to: CGPoint) {
    let g = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: colors as CFArray, locations: locations)!
    ctx.drawLinearGradient(g, start: from, end: to, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
}

func radial(_ ctx: CGContext, _ inner: CGColor, _ outer: CGColor, center: CGPoint, radius: CGFloat) {
    let g = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: [inner, outer] as CFArray, locations: [0, 1])!
    ctx.drawRadialGradient(g, startCenter: center, startRadius: 0, endCenter: center, endRadius: radius, options: [])
}

func drawIcon(_ ctx: CGContext) {
    let body = CGRect(x: 100, y: 100, width: 824, height: 824)
    let shape = squircle(body)

    // Drop shadow.
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: 36, color: color(0x000000, 0.45))
    ctx.addPath(shape)
    ctx.setFillColor(color(0x0B0D24))
    ctx.fillPath()
    ctx.restoreGState()

    // Background: deep navy with colored glows.
    ctx.saveGState()
    ctx.addPath(shape)
    ctx.clip()
    linear(ctx, [color(0x1B1F52), color(0x0A0B1F)], [0, 1], from: CGPoint(x: 200, y: 924), to: CGPoint(x: 824, y: 100))
    radial(ctx, color(0xFF3D9A, 0.55), color(0xFF3D9A, 0), center: CGPoint(x: 210, y: 210), radius: 560)
    radial(ctx, color(0x22D3EE, 0.45), color(0x22D3EE, 0), center: CGPoint(x: 860, y: 860), radius: 520)
    radial(ctx, color(0x7C3AED, 0.55), color(0x7C3AED, 0), center: CGPoint(x: 512, y: 560), radius: 420)

    // Monitor stand.
    let neck = CGPath(roundedRect: CGRect(x: 470, y: 268, width: 84, height: 110), cornerWidth: 10, cornerHeight: 10, transform: nil)
    let base = CGPath(roundedRect: CGRect(x: 372, y: 246, width: 280, height: 38), cornerWidth: 19, cornerHeight: 19, transform: nil)
    for part in [neck, base] {
        ctx.saveGState()
        ctx.addPath(part)
        ctx.clip()
        linear(ctx, [color(0xE9E7FF, 0.95), color(0x9C95D6, 0.9)], [0, 1], from: CGPoint(x: 512, y: 380), to: CGPoint(x: 512, y: 246))
        ctx.restoreGState()
    }

    // Monitor bezel (glass).
    let bezelRect = CGRect(x: 214, y: 360, width: 596, height: 412)
    let bezel = CGPath(roundedRect: bezelRect, cornerWidth: 62, cornerHeight: 62, transform: nil)
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -18), blur: 40, color: color(0x05061A, 0.6))
    ctx.addPath(bezel)
    ctx.setFillColor(color(0xFFFFFF, 0.14))
    ctx.fillPath()
    ctx.restoreGState()
    ctx.saveGState()
    ctx.addPath(bezel)
    ctx.clip()
    linear(ctx, [color(0xFFFFFF, 0.28), color(0xFFFFFF, 0.06)], [0, 1], from: CGPoint(x: 512, y: 772), to: CGPoint(x: 512, y: 360))
    ctx.restoreGState()

    // Screen: sunrise wallpaper.
    let screenRect = bezelRect.insetBy(dx: 24, dy: 24)
    let screen = CGPath(roundedRect: screenRect, cornerWidth: 40, cornerHeight: 40, transform: nil)
    ctx.saveGState()
    ctx.addPath(screen)
    ctx.clip()
    linear(ctx, [color(0x2B1B6B), color(0x7C3AED), color(0xFF3D7F), color(0xFF8A3D)], [0, 0.4, 0.75, 1],
           from: CGPoint(x: 512, y: screenRect.maxY), to: CGPoint(x: 512, y: screenRect.minY))
    // Horizon: darker water below the sun line.
    linear(ctx, [color(0x1A0E3D, 0), color(0x1A0E3D, 0.6)], [0, 1],
           from: CGPoint(x: 512, y: screenRect.minY + 120), to: CGPoint(x: 512, y: screenRect.minY))
    let horizon = screenRect.minY + 78
    let sunCenter = CGPoint(x: 512, y: horizon)
    radial(ctx, color(0xFFE08A, 0.95), color(0xFF9A4D, 0), center: sunCenter, radius: 300)
    ctx.saveGState()
    ctx.clip(to: CGRect(x: screenRect.minX, y: horizon, width: screenRect.width, height: screenRect.height))
    ctx.addEllipse(in: CGRect(x: sunCenter.x - 118, y: sunCenter.y - 118, width: 236, height: 236))
    ctx.clip()
    linear(ctx, [color(0xFFFBE0), color(0xFFC857)], [0, 1], from: CGPoint(x: 512, y: horizon + 118), to: CGPoint(x: 512, y: horizon))
    ctx.restoreGState()
    // Reflection stripes on the water.
    for (i, w) in [180.0, 130.0, 80.0].enumerated() {
        let y = horizon - 18 - CGFloat(i) * 20
        ctx.addPath(CGPath(roundedRect: CGRect(x: 512 - w / 2, y: y, width: w, height: 8), cornerWidth: 4, cornerHeight: 4, transform: nil))
    }
    ctx.setFillColor(color(0xFFD27A, 0.75))
    ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.addPath(screen)
    ctx.clip()
    // Screen glare.
    ctx.move(to: CGPoint(x: screenRect.minX, y: screenRect.maxY))
    ctx.addLine(to: CGPoint(x: screenRect.minX + 300, y: screenRect.maxY))
    ctx.addLine(to: CGPoint(x: screenRect.minX + 110, y: screenRect.minY))
    ctx.addLine(to: CGPoint(x: screenRect.minX, y: screenRect.minY))
    ctx.closePath()
    ctx.setFillColor(color(0xFFFFFF, 0.07))
    ctx.fillPath()
    ctx.restoreGState()

    // Bezel edge highlight.
    ctx.addPath(bezel)
    ctx.setStrokeColor(color(0xFFFFFF, 0.45))
    ctx.setLineWidth(3)
    ctx.strokePath()

    // Glass sheen across the top of the icon.
    ctx.addPath(shape)
    ctx.clip()
    linear(ctx, [color(0xFFFFFF, 0.20), color(0xFFFFFF, 0)], [0, 1], from: CGPoint(x: 512, y: 924), to: CGPoint(x: 512, y: 560))
    ctx.restoreGState()

    // Inner rim.
    ctx.addPath(shape)
    ctx.setStrokeColor(color(0xFFFFFF, 0.16))
    ctx.setLineWidth(4)
    ctx.strokePath()
}

func render(_ px: Int) -> Data {
    let ctx = CGContext(data: nil, width: px, height: px, bitsPerComponent: 8, bytesPerRow: 0,
                        space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.scaleBy(x: CGFloat(px) / canvas, y: CGFloat(px) / canvas)
    ctx.interpolationQuality = .high
    drawIcon(ctx)
    let rep = NSBitmapImageRep(cgImage: ctx.makeImage()!)
    return rep.representation(using: .png, properties: [:])!
}

let sizes: [(String, Int)] = [
    ("16x16", 16), ("16x16@2x", 32), ("32x32", 32), ("32x32@2x", 64),
    ("128x128", 128), ("128x128@2x", 256), ("256x256", 256), ("256x256@2x", 512),
    ("512x512", 512), ("512x512@2x", 1024),
]
let iconset = URL(fileURLWithPath: "build/AppIcon.iconset")
try? FileManager.default.removeItem(at: iconset)
try! FileManager.default.createDirectory(at: iconset, withIntermediateDirectories: true)
for (name, px) in sizes {
    try! render(px).write(to: iconset.appendingPathComponent("icon_\(name).png"))
}
try! FileManager.default.createDirectory(at: URL(fileURLWithPath: "docs"), withIntermediateDirectories: true)
try! render(512).write(to: URL(fileURLWithPath: "docs/icon.png"))

let task = Process()
task.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
task.arguments = ["-c", "icns", iconset.path, "-o", "resources/AppIcon.icns"]
try! task.run()
task.waitUntilExit()
print(task.terminationStatus == 0 ? "wrote resources/AppIcon.icns and docs/icon.png" : "iconutil failed")
