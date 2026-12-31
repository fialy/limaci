// The pictures of the icon "The L", from design/icon/svg/limaci*.svg
// (limaci.py): the iPhone's Assets.xcassets/AppIcon.appiconset. Overwrites
// only that. The Mac's is made by snail.swift.
//
//     swift design/icon/limaci.swift
import AppKit

let icons = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent()
let root = icons.deletingLastPathComponent().deletingLastPathComponent()
let files = FileManager.default

func art(_ name: String) -> NSImage {
    guard let i = NSImage(contentsOf: icons.appendingPathComponent("svg/\(name).svg")) else { fatalError("no \(name).svg") }
    return i
}

/// Draws `side` pixels square, sRGB, as a PNG at `to`. `clear`: with alpha.
func png(_ side: Int, clear: Bool, to: URL, draw: (CGContext, CGFloat) -> Void) throws {
    let info = clear ? CGImageAlphaInfo.premultipliedLast : .noneSkipLast
    let c = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: info.rawValue)!
    c.interpolationQuality = .high
    NSGraphicsContext.current = NSGraphicsContext(cgContext: c, flipped: false)
    draw(c, CGFloat(side))
    try NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!.write(to: to)
}

// The iPhone's: square and opaque, the system rounds it.
let ios = root.appendingPathComponent("ios/LearningSkills/Assets.xcassets/AppIcon.appiconset")
try files.createDirectory(at: ios, withIntermediateDirectories: true)
var images: [String] = []
let sizes: [(String, CGFloat, [Int])] = [("20", 20, [2, 3]), ("29", 29, [2, 3]), ("38", 38, [2, 3]), ("40", 40, [2, 3]), ("60", 60, [2, 3]), ("64", 64, [2, 3]), ("68", 68, [2]), ("76", 76, [2]), ("83.5", 83.5, [2]), ("1024", 1024, [1])]
for (name, points, scales) in sizes {
    for scale in scales {
        for look in ["", "-dark", "-tinted"] {
            let file = "icon-\(name)@\(scale)x\(look).png"
            try png(Int(points * CGFloat(scale)), clear: false, to: ios.appendingPathComponent(file)) { _, side in
                art((points <= 32 ? "limaci-small" : "limaci") + look).draw(in: CGRect(x: 0, y: 0, width: side, height: side))
            }
            let appearance = look.isEmpty ? "" : "\"appearances\" : [ { \"appearance\" : \"luminosity\", \"value\" : \"\(look.dropFirst())\" } ], "
            let times = scale == 1 ? "" : "\"scale\" : \"\(scale)x\", "
            images.append("    { \(appearance)\"filename\" : \"\(file)\", \"idiom\" : \"universal\", \"platform\" : \"ios\", \(times)\"size\" : \"\(name)x\(name)\" }")
        }
    }
}
let contents = "{\n  \"images\" : [\n\(images.joined(separator: ",\n"))\n  ],\n  \"info\" : { \"author\" : \"xcode\", \"version\" : 1 }\n}\n"
try contents.write(to: ios.appendingPathComponent("Contents.json"), atomically: true, encoding: .utf8)
print("wrote \(images.count) pictures for the iPhone")
