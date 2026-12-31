#if TEST
import UIKit

/// Only in the simulator's test build: follows the same step lines as the Android tests (see apk/test/dfc/cloud/Desk.java), then quits.
enum Steps {
    static var saved: URL?
    static func on<T>(_ f: @escaping () -> T) -> T { DispatchQueue.main.sync(execute: f) }
    static func beat(_ s: Double = 0.35) { Thread.sleep(forTimeInterval: s) }
    static func run(_ m: Main) {
        guard let p = ProcessInfo.processInfo.environment["DFC_STEPS"], let all = try? String(contentsOfFile: p, encoding: .utf8) else { return }
        setvbuf(stdout, nil, _IONBF, 0)
        Thread.detachNewThread { beat(1.5); for l in all.split(separator: "\n") { step(m, String(l)); beat() }; exit(0) }
    }
    static func seen(_ m: Main) -> [(String, CGPoint)] { on { m.screen.setNeedsDisplay(); m.screen.layer.displayIfNeeded(); return m.screen.texts } }
    static func idle() {
        for _ in 0..<600 { beat(0.1); if !on({ UIApplication.shared.isIdleTimerDisabled }) { beat(0.3); if !on({ UIApplication.shared.isIdleTimerDisabled }) { return } } }
        print("STUCK")
    }
    static func step(_ m: Main, _ l: String) {
        let c = String(l.prefix { $0 != ":" }), v = String(l.dropFirst(c.count + 1))
        let tap = { (p: CGPoint) in on { m.screen.touch(0, p) }; beat(0.05); on { m.screen.touch(2, p) } }
        switch c {
        case "tap": if let t = seen(m).last(where: { $0.0 == v }) { tap(t.1) } else { print("MISSING \(v)") }
        case "type":
            let i = Int(v.prefix(1))!
            on { if let t = m.boxes[i], !t.isHidden { t.becomeFirstResponder(); t.text = ""; t.insertText(String(v.dropFirst(2))) } else { print("NO BOX \(i)") } }
        case "wait": idle()
        case "pick": on { m.chosen(v.split(separator: "|").map { URL(fileURLWithPath: String($0)) }) }
        case "saved": if let u = on({ saved }) { print("saved \(u.lastPathComponent)"); try? FileManager.default.removeItem(atPath: v); try! FileManager.default.copyItem(atPath: u.path, toPath: v) } else { print("NOT SAVED") }
        case "add": let s = seen(m); _ = s; on { let b = m.screen.bounds; m.screen.touch(0, CGPoint(x: b.maxX - 44, y: b.maxY - m.screen.safeAreaInsets.bottom - 104)); m.screen.touch(2, CGPoint(x: b.maxX - 44, y: b.maxY - m.screen.safeAreaInsets.bottom - 104)) }
        case "back": on { m.act(rust(4)) }
        case "shot":
            beat(0.4)
            let d: Data? = on { let w = m.view.window!; return UIGraphicsImageRenderer(bounds: w.bounds).pngData { _ in w.drawHierarchy(in: w.bounds, afterScreenUpdates: true) } }
            try! d!.write(to: URL(fileURLWithPath: v))
        case "text": print("screen | " + seen(m).map { $0.0 }.joined(separator: " | "))
        default: print("BAD STEP \(l)")
        }
    }
}
#endif
