// The Mac icon "Circles on plum", from design/icon/svg/circles*.svg
// (circles.py): design/icon/circles.icns, and the same file as the app's
// assets/AppIcon.icns. Overwrites only those. Another place may be named, and a look (-dark, -tinted), for
// pictures to look at.
//
//     swift design/icon/circles.swift [<new .icns> [<look>]]
//
// Made as the icon before it was: 824 in 1024 with a soft shadow,
// and from 32 pt down the whole square without one. Its corners are round by
// 22.5 % of its side.
import AppKit

let icons = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent()
let files = FileManager.default
let to = CommandLine.arguments.count > 1 ? URL(fileURLWithPath: CommandLine.arguments[1]) : icons.appendingPathComponent("circles.icns")
let look = CommandLine.arguments.count > 2 ? CommandLine.arguments[2] : ""

func art(_ name: String) -> NSImage {
    guard let i = NSImage(contentsOf: icons.appendingPathComponent("svg/\(name).svg")) else { fatalError("no \(name).svg") }
    return i
}

let set = files.temporaryDirectory.appendingPathComponent("circles-\(ProcessInfo.processInfo.processIdentifier).iconset")
try files.createDirectory(at: set, withIntermediateDirectories: true)
for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let px = points * scale, side = CGFloat(px)
        let c = CGContext(data: nil, width: px, height: px, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        c.interpolationQuality = .high
        NSGraphicsContext.current = NSGraphicsContext(cgContext: c, flipped: false)
        let whole = CGRect(x: 0, y: 0, width: side, height: side)
        let at = points <= 32 ? whole : whole.insetBy(dx: side * 100 / 1024, dy: side * 100 / 1024)
        let round = at.width * 0.225
        let path = CGPath(roundedRect: at, cornerWidth: round, cornerHeight: round, transform: nil)
        if points > 32 {
            c.saveGState()
            c.setShadow(offset: CGSize(width: 0, height: -side * 12 / 1024), blur: side * 28 / 1024, color: CGColor(gray: 0, alpha: 0.36))
            c.addPath(path)
            c.setFillColor(CGColor(srgbRed: 0.373, green: 0.125, blue: 0.278, alpha: 1))
            c.fillPath()
            c.restoreGState()
        }
        c.addPath(path)
        c.clip()
        art((at.width <= 40 ? "circles-small" : "circles") + look).draw(in: at)
        let name = "icon_\(points)x\(points)\(scale == 2 ? "@2x" : "").png"
        try NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!.write(to: set.appendingPathComponent(name))
    }
}
let tool = Process()
tool.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
tool.arguments = ["-c", "icns", set.path, "-o", to.path]
try tool.run()
tool.waitUntilExit()
try files.removeItem(at: set)
guard tool.terminationStatus == 0 else { fatalError("iconutil failed") }
if CommandLine.arguments.count == 1 {
    let app = icons.deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("assets/AppIcon.icns")
    try Data(contentsOf: to).write(to: app)
    print("wrote \(app.path)")
}
print("wrote \(to.path)")
