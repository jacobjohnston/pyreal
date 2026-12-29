// Draws Horizon's `Code` family from Fira Code: one glyph page and its rows of `fonts.json`.
//
//     swift tools/code-font/bake.swift FiraCode-Regular.ttf pyreal/client/crates/horizon/pieces
//
// Each glyph is a cell as wide as the font's advance with a pixel around it, as the other
// families' pages have. The page is the last one, `font-6.png`.
import CoreGraphics
import CoreText
import Foundation
import ImageIO

let args = CommandLine.arguments
guard args.count == 3 else { fatalError("bake.swift <font> <pieces folder>") }
let pieces = URL(fileURLWithPath: args[2])
let page = 6
let side = 2048
let sizes = Array(8...24) + [26, 28, 30, 32, 36, 40, 48]

let url = URL(fileURLWithPath: args[1]) as CFURL
let made = CTFontManagerCreateFontDescriptorsFromURL(url) as! [CTFontDescriptor]
let tableURL = pieces.appendingPathComponent("fonts.json")
var table = try! JSONSerialization.jsonObject(with: Data(contentsOf: tableURL)) as! [String: Any]
var families = table["families"] as! [String: Any]
let body = (families["Body"] as! [String: Any])["sizes"] as! [[String: Any]]
let chars = (body[0]["glyphs"] as! [[Int]]).map { $0[0] }

let grey = CGColorSpaceCreateDeviceGray()
let ctx = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side,
                    space: grey, bitmapInfo: CGImageAlphaInfo.none.rawValue)!
ctx.setFillColor(gray: 0, alpha: 1)
ctx.fill(CGRect(x: 0, y: 0, width: side, height: side))
ctx.setFillColor(gray: 1, alpha: 1)
ctx.setShouldAntialias(true)
ctx.setShouldSmoothFonts(false)

var (x, y, row) = (0, 0, 0)
var out: [String] = []
for size in sizes {
    let font = CTFontCreateWithFontDescriptor(made[0], CGFloat(size), nil)
    let ascent = Int(CTFontGetAscent(font).rounded(.up))
    let descent = Int(CTFontGetDescent(font).rounded(.up))
    var glyphs: [String] = []
    for code in chars {
        var units = Array(String(UnicodeScalar(code)!).utf16)
        var ids = [CGGlyph](repeating: 0, count: units.count)
        guard CTFontGetGlyphsForCharacters(font, &units, &ids, units.count), ids[0] != 0 else { continue }
        var advance = CGSize.zero
        CTFontGetAdvancesForGlyphs(font, .horizontal, ids, &advance, 1)
        let step = Int(advance.width.rounded())
        // As tall as what is drawn: lines are centred by the capitals' boxes.
        let ink = CTFontGetBoundingRectsForGlyphs(font, .horizontal, ids, nil, 1)
        let top = ink.isEmpty ? 0 : ascent - Int(ink.maxY.rounded(.up))
        let bottom = ink.isEmpty ? 0 : ascent - Int(ink.minY.rounded(.down))
        let (w, h) = (step + 2, bottom - top + 2)
        if x + w > side { x = 0; y += row + 1; row = 0 }
        row = max(row, h)
        precondition(y + h <= side, "the page is full")
        ctx.saveGState()
        ctx.clip(to: CGRect(x: x, y: side - y - h, width: w, height: h))
        // Centred where the step was rounded, its baseline on a whole pixel.
        let inset = 1 + (CGFloat(step) - advance.width) / 2
        var at = CGPoint(x: CGFloat(x) + inset, y: CGFloat(side - y - 1 + top - ascent))
        CTFontDrawGlyphs(font, ids, &at, 1, ctx)
        ctx.restoreGState()
        glyphs.append("[\(code),\(page),\(x),\(y),\(w),\(h),-2,\(top - 1)]")
        x += w + 1
    }
    out.append("{\"size\":\(size),\"line_height\":\(ascent + descent),\"ascent\":\(ascent),\"glyphs\":[\(glyphs.joined(separator: ","))],\"kerning\":[]}")
}

let png = pieces.appendingPathComponent("font-\(page).png") as CFURL
let dest = CGImageDestinationCreateWithURL(png, "public.png" as CFString, 1, nil)!
CGImageDestinationAddImage(dest, ctx.makeImage()!, nil)
precondition(CGImageDestinationFinalize(dest))

// The rest of the table stays byte for byte.
var text = try! String(contentsOf: tableURL, encoding: .utf8)
if let old = text.range(of: ",\"Code\":") {
    text = String(text[..<old.lowerBound]) + "}}"
}
precondition(text.hasSuffix("}}"))
text = String(text.dropLast(2)) + ",\"Code\":{\"factor\":1.08,\"sizes\":[\(out.joined(separator: ","))]}}}"
text = text.replacingOccurrences(of: "{\"pages\":6,", with: "{\"pages\":\(page + 1),")
try! text.write(to: tableURL, atomically: true, encoding: .utf8)
print("\(sizes.count) sizes, \(y + row) rows of \(side)")
