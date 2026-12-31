import CryptoKit
import Foundation
import Security

// The bridge to Rust, and the services that need no window. The same job as Core.java on Android.

/// Big-endian, like the Rust side.
struct Out {
    var d = Data()
    mutating func int(_ v: Int) { withUnsafeBytes(of: Int32(truncatingIfNeeded: v).bigEndian) { d.append(contentsOf: $0) } }
    mutating func long(_ v: Int64) { withUnsafeBytes(of: v.bigEndian) { d.append(contentsOf: $0) } }
    mutating func float(_ v: CGFloat) { withUnsafeBytes(of: Float(v).bitPattern.bigEndian) { d.append(contentsOf: $0) } }
}
struct In {
    let b: [UInt8]
    var at = 0
    init(_ d: Data) { b = [UInt8](d) }
    var left: Int { b.count - at }
    mutating func byte() -> Int { at += 1; return Int(b[at - 1]) }
    mutating func bits() -> UInt32 { at += 4; return UInt32(b[at - 4]) << 24 | UInt32(b[at - 3]) << 16 | UInt32(b[at - 2]) << 8 | UInt32(b[at - 1]) }
    mutating func int() -> Int { Int(Int32(bitPattern: bits())) }
    mutating func long() -> Int64 { let h = UInt64(bits()); return Int64(bitPattern: h << 32 | UInt64(bits())) }
    mutating func float() -> CGFloat { CGFloat(Float(bitPattern: bits())) }
    mutating func text() -> String { let n = int(); at += n; return String(decoding: b[(at - n)..<at], as: UTF8.self) }
    func rest() -> Data { Data(b[at...]) }
}

/// 0 start, 1 draw, 2 touch, 3 text box changed, 4 back, 5 do the queued work, 6 files picked, 7 transfer progress, 8 save target picked.
@discardableResult func rust(_ op: Int32, _ d: Data = Data()) -> Data {
    var n = 0
    let p = d.withUnsafeBytes { dfc_rust(op, $0.bindMemory(to: UInt8.self).baseAddress, d.count, &n) }
    guard let p = p else { return Data() }
    defer { dfc_drop(p, n) }
    return Data(bytes: p, count: n)
}

/// Rust asks for something. Runs on the worker thread.
@_cdecl("dfc_up")
public func dfcUp(_ op: Int32, _ data: UnsafePointer<UInt8>, _ n: Int, _ len: UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<UInt8>? {
    autoreleasepool {
        guard let r = try? serve(op, n == 0 ? Data() : Data(bytes: data, count: n)) else { return nil }
        guard let m = malloc(max(r.count, 1)) else { return nil }
        let p = m.assumingMemoryBound(to: UInt8.self)
        r.copyBytes(to: p, count: r.count)
        len.pointee = r.count
        return p
    }
}

struct Failed: Error {}
private var src: FileHandle?, srcURL: URL?
private var dst: FileHandle?, dstURL: URL?, dstName = ""
let picked = FileManager.default.temporaryDirectory.appendingPathComponent("picked", isDirectory: true)

private func serve(_ op: Int32, _ d: Data) throws -> Data {
    let fm = FileManager.default
    switch op {
    case 1: return Http.shared.go(d)
    case 2: return try gcm(d)
    case 3: var i = In(d); return try random(i.int())
    case 4:     // open a picked file: its size and name
        guard let u = URL(string: String(decoding: d, as: UTF8.self)), let size = try fm.attributesOfItem(atPath: u.path)[.size] as? NSNumber else { throw Failed() }
        src = try FileHandle(forReadingFrom: u); srcURL = u
        var o = Out(); o.long(size.int64Value); o.d.append(Data(u.lastPathComponent.precomposedStringWithCanonicalMapping.utf8))
        return o.d
    case 5:
        guard let f = src else { throw Failed() }
        var i = In(d); let n = i.int(); var r = Data()
        while r.count < n { guard let x = try f.read(upToCount: n - r.count), !x.isEmpty else { break }; r.append(x) }
        return r
    case 6:     // done with it; what was picked is our own copy
        try? src?.close(); src = nil
        if let u = srcURL, u.path.contains("/picked/") { try? fm.removeItem(at: u.deletingLastPathComponent()) }
        return Data()
    case 7:     // save under a temporary name first, so a broken download never shows up in Files
        dstName = String(decoding: d, as: UTF8.self)
        let u = fm.temporaryDirectory.appendingPathComponent("saving")
        try? fm.removeItem(at: u)
        guard fm.createFile(atPath: u.path, contents: nil) else { throw Failed() }
        dst = try FileHandle(forWritingTo: u); dstURL = u
        return Data()
    case 8:
        guard let f = dst else { throw Failed() }
        var i = In(d.prefix(8))
        try f.seek(toOffset: UInt64(i.long()))
        try f.write(contentsOf: d.dropFirst(8))
        return Data()
    case 9: DispatchQueue.main.async { Main.now?.screen.setNeedsDisplay() }; return Data()
    case 10: try Link.keep(d); return Data()
    case 11:
        guard let f = dst, let u = dstURL else { throw Failed() }
        dst = nil
        defer { try? fm.removeItem(at: u) }
        try f.close()
        if d.first == 1 {
            let to = free(dstName)
            try fm.moveItem(at: u, to: to)
            DispatchQueue.main.async { Main.now?.saved(to) }
        }
        return Data()
    default: throw Failed()
    }
}

/// A name in the app's folder that is not taken: "a.txt", then "a 2.txt".
private func free(_ name: String) -> URL {
    let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0], n = name as NSString
    var u = dir.appendingPathComponent(name), i = 2
    while FileManager.default.fileExists(atPath: u.path) {
        u = dir.appendingPathComponent("\(n.deletingPathExtension) \(i)" + (n.pathExtension.isEmpty ? "" : "." + n.pathExtension)); i += 1
    }
    return u
}

private func random(_ n: Int) throws -> Data {
    var b = [UInt8](repeating: 0, count: n)
    guard SecRandomCopyBytes(kSecRandomDefault, n, &b) == errSecSuccess else { throw Failed() }
    return Data(b)
}

/// In: encrypt?, key(32), aad length and bytes, then nonce(12) | text | tag(16). Out: the same three.
private func gcm(_ d: Data) throws -> Data {
    let key = SymmetricKey(data: d[1..<33]), at = 34 + Int(d[33]), aad = d[34..<at], box = d[at...]
    if d[0] == 1 {
        guard let r = try AES.GCM.seal(box.dropFirst(12).dropLast(16), using: key, nonce: AES.GCM.Nonce(), authenticating: aad).combined else { throw Failed() }
        return r
    }
    return try box.prefix(12) + AES.GCM.open(AES.GCM.SealedBox(combined: box), using: key, authenticating: aad) + Data(count: 16)
}

/// The bot token and key, in the Keychain, never leaving this phone. An app signed without an ID has no Keychain;
/// then they go in a private file that iOS keeps encrypted while the phone is locked, left out of backups.
enum Link {
    static let q: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: "dfc.cloud", kSecAttrAccount: "link"]
    static let file = FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask)[0].appendingPathComponent("link")
    static func keep(_ d: Data) throws {
        forget()
        var a = q; a[kSecValueData] = d; a[kSecAttrAccessible] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let s = SecItemAdd(a as CFDictionary, nil)
        if s != errSecSuccess {
            NSLog("Keychain unavailable (%d), using a protected file", Int(s))
            try d.write(to: file, options: [.atomic, .completeFileProtection])
            var u = file, v = URLResourceValues(); v.isExcludedFromBackup = true
            try u.setResourceValues(v)
        }
        UserDefaults.standard.set(true, forKey: "linked")
    }
    static func forget() { SecItemDelete(q as CFDictionary); try? FileManager.default.removeItem(at: file); UserDefaults.standard.removeObject(forKey: "linked") }
    static func read() -> Data {
        // The Keychain outlives a deleted app; a fresh install starts clean.
        if !UserDefaults.standard.bool(forKey: "linked") { forget(); return Data() }
        var a = q, r: CFTypeRef?; a[kSecReturnData] = true
        if SecItemCopyMatching(a as CFDictionary, &r) == errSecSuccess, let d = r as? Data { return d }
        return (try? Data(contentsOf: file)) ?? Data()
    }
}

/// One request at a time. Code 0 means no answer. An API answer is always read to its end: it may name a message that Stop has to clean up.
final class Http: NSObject, URLSessionDataDelegate {
    static let shared = Http()
    static let most = (64 << 20) + 65536
    private let lock = NSLock()
    private var stopping = false
    private var task: URLSessionTask?, body = Data(), sent = 0, told = 0, api = false, big = false, bad = false
    private var done = DispatchSemaphore(value: 0)
    private lazy var session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 60; c.httpShouldSetCookies = false; c.urlCache = nil
        return URLSession(configuration: c, delegate: self, delegateQueue: nil)
    }()

    var stop: Bool { get { lock.lock(); defer { lock.unlock() }; return stopping } set { lock.lock(); stopping = newValue; lock.unlock() } }

    private func answer(_ code: Int, _ wait: Int = 0, _ b: Data = Data()) -> Data { var o = Out(); o.int(code); o.int(wait); o.d.append(b); return o.d }

    func go(_ d: Data) -> Data {
        var i = In(d)
        let verb = i.text(), url = i.text(), type = i.text(), token = i.text(), up = i.rest()
        guard let u = URL(string: url) else { return answer(0) }
        stop = false
        var r = URLRequest(url: u)
        r.httpMethod = verb
        r.setValue("DiscordBot (https://localhost, 1.0)", forHTTPHeaderField: "User-Agent")
        r.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
        if !token.isEmpty { r.setValue("Bot " + token, forHTTPHeaderField: "Authorization") }
        if !up.isEmpty { r.setValue(type, forHTTPHeaderField: "Content-Type") }
        let t = up.isEmpty ? session.dataTask(with: r) : session.uploadTask(with: r, from: up)
        let end = DispatchSemaphore(value: 0)
        lock.lock(); task = t; body = Data(); sent = 0; told = 0; api = !token.isEmpty; big = up.count > 262144; bad = false; done = end; lock.unlock()
        t.resume()
        while end.wait(timeout: .now() + .milliseconds(100)) == .timedOut {
            lock.lock(); let cut = stopping && (!api || sent < up.count); lock.unlock()
            if cut { t.cancel() }
        }
        lock.lock(); defer { task = nil; body = Data(); lock.unlock() }
        guard !bad, let h = t.response as? HTTPURLResponse else { return answer(0) }
        let wait = h.statusCode == 429 ? Double(h.value(forHTTPHeaderField: "Retry-After") ?? "").map { Int(min($0, 3600).rounded(.up)) } ?? 2 : 2
        return answer(h.statusCode, wait, body)
    }
    private func progress(_ n: Int) { var o = Out(); o.long(Int64(n)); rust(7, o.d); DispatchQueue.main.async { Main.now?.screen.setNeedsDisplay() } }

    func urlSession(_ s: URLSession, task t: URLSessionTask, didSendBodyData b: Int64, totalBytesSent n: Int64, totalBytesExpectedToSend all: Int64) {
        lock.lock(); let mine = t === task; if mine { sent = Int(n) }; let tell = mine && big; lock.unlock()
        if tell { progress(Int(n)) }
    }
    func urlSession(_ s: URLSession, dataTask t: URLSessionDataTask, didReceive d: Data) {
        lock.lock()
        guard t === task else { lock.unlock(); return }
        body.append(d)
        let n = body.count, over = n > Http.most, tell = !api && n - told > 131072
        if over { bad = true }
        if tell { told = n }
        lock.unlock()
        if over { t.cancel() }
        if tell { progress(n) }
    }
    func urlSession(_ s: URLSession, task t: URLSessionTask, didCompleteWithError e: Error?) {
        lock.lock(); let mine = t === task; if mine, e != nil { bad = true }; let d = done; lock.unlock()
        if mine { d.signal() }
    }
    /// The bot token goes to Discord only, so an API answer never leads anywhere else.
    func urlSession(_ s: URLSession, task t: URLSessionTask, willPerformHTTPRedirection r: HTTPURLResponse, newRequest q: URLRequest, completionHandler go: @escaping (URLRequest?) -> Void) {
        lock.lock(); let a = api; lock.unlock()
        go(a ? nil : q)
    }
}
