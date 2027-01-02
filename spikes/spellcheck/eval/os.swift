import AppKit

struct D: Decodable { let clean: [String]; let err: [[String]] }
let d = try JSONDecoder().decode(D.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1])))
let c = NSSpellChecker.shared
print("ko available:", c.availableLanguages.filter { $0.hasPrefix("ko") })
let tag = NSSpellChecker.uniqueSpellDocumentTag()
func flags(_ s: String) -> [String] {
    var out: [String] = []
    let ns = s as NSString
    var start = 0
    while start < ns.length {
        let r = c.checkSpelling(of: s, startingAt: start, language: "ko", wrap: false, inSpellDocumentWithTag: tag, wordCount: nil)
        if r.location == NSNotFound || r.length == 0 { break }
        let g = c.guesses(forWordRange: r, in: s, language: "ko", inSpellDocumentWithTag: tag) ?? []
        out.append("\(ns.substring(with: r))->\(g.first ?? "?")")
        start = r.location + r.length
    }
    return out
}
let fp = d.clean.map { flags($0) }.filter { !$0.isEmpty }
print("clean", d.clean.count, "flagged", fp.count, fp)
var seen: [String: [Int]] = [:]
for e in d.err {
    let f = flags(e[0])
    var a = seen[e[2]] ?? [0, 0]
    a[0] += 1
    if !f.isEmpty { a[1] += 1 }
    seen[e[2]] = a
    print(e[2], f)
}
print(seen)
