import PhotosUI
import UIKit
import UniformTypeIdentifiers

// The window. Paints the shapes Rust lists, places real text boxes where Rust asks, and passes touches on.

@main final class Delegate: UIResponder, UIApplicationDelegate {
    func application(_ a: UIApplication, didFinishLaunchingWithOptions o: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        try? FileManager.default.removeItem(at: picked)
        return true
    }
    func application(_ a: UIApplication, configurationForConnecting s: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let c = UISceneConfiguration(name: nil, sessionRole: s.role)
        c.delegateClass = Scene.self
        return c
    }
}
final class Scene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    func scene(_ s: UIScene, willConnectTo x: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let s = s as? UIWindowScene else { return }
        let w = UIWindow(windowScene: s)
        w.overrideUserInterfaceStyle = .dark
        w.rootViewController = Main.now ?? Main()
        w.makeKeyAndVisible()
        window = w
    }
}

func color(_ c: Int) -> UIColor {
    UIColor(red: CGFloat(c >> 16 & 255) / 255, green: CGFloat(c >> 8 & 255) / 255, blue: CGFloat(c & 255) / 255, alpha: CGFloat(c >> 24 & 255) / 255)
}
func stamp() -> Int64 { Int64(Date().timeIntervalSince1970 * 1000) }

final class Main: UIViewController, UIDocumentPickerDelegate, PHPickerViewControllerDelegate, UITextFieldDelegate {
    static var now: Main?
    let screen = Screen()
    var boxes = [Int: UITextField]()
    var keyboard: CGFloat = 0
    private var job = UIBackgroundTaskIdentifier.invalid

    override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }
    override func loadView() { view = screen }
    override func viewDidLoad() {
        Main.now = self
        screen.main = self
        let edge = UIScreenEdgePanGestureRecognizer(target: self, action: #selector(swiped))
        edge.edges = .left
        screen.addGestureRecognizer(edge)
        NotificationCenter.default.addObserver(self, selector: #selector(keys), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        var api = "https://discord.com/api/v10"
        #if TEST
        api = ProcessInfo.processInfo.environment["DFC_API"] ?? api
        #endif
        var o = Out(); o.int(api.utf8.count); o.d.append(Data(api.utf8)); o.d.append(Link.read())
        act(rust(0, o.d))
        #if TEST
        Steps.run(self)
        #endif
    }
    override func viewSafeAreaInsetsDidChange() { super.viewSafeAreaInsetsDidChange(); screen.setNeedsDisplay() }

    @objc func keys(_ n: Notification) {
        guard let r = n.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
        keyboard = max(0, screen.bounds.maxY - screen.convert(r, from: nil).minY)
        screen.setNeedsDisplay()
    }
    /// iPhones have no Back button; a swipe from the left edge does the same.
    @objc func swiped(_ g: UIGestureRecognizer) { if g.state == .recognized { act(rust(4)) } }

    /// Does what Rust answered: a list of code and text.
    func act(_ r: Data) {
        var b = In(r)
        while b.left >= 8 {
            let code = b.int(), s = b.text()
            switch code {
            case 1: work()
            case 2: pick()
            case 3: act(rust(8, Data(s.utf8)))      // straight into the app's folder in Files
            case 4: if let u = URL(string: s) { UIApplication.shared.open(u) }
            case 5: view.endEditing(true)
            case 6: Link.forget()
            case 7: Http.shared.stop = true
            default: break
            }
        }
        screen.setNeedsDisplay()
    }
    /// iOS pauses apps that leave the screen; this asks for the short extra time it allows, to end the part under way.
    func work() {
        let free = { [weak self] in
            guard let self = self, self.job != .invalid else { return }
            UIApplication.shared.endBackgroundTask(self.job); self.job = .invalid
        }
        free()
        job = UIApplication.shared.beginBackgroundTask(expirationHandler: free)
        let t = Thread { rust(5); DispatchQueue.main.async(execute: free) }
        t.stackSize = 2 << 20
        t.start()
    }

    // ------------------------------------------------------------ pickers

    func pick() {
        let a = UIAlertController(title: nil, message: nil, preferredStyle: .actionSheet)
        a.addAction(UIAlertAction(title: "Photos & videos", style: .default) { _ in
            var c = PHPickerConfiguration(); c.selectionLimit = 0; c.preferredAssetRepresentationMode = .current
            let p = PHPickerViewController(configuration: c); p.delegate = self
            self.present(p, animated: true)
        })
        a.addAction(UIAlertAction(title: "Files", style: .default) { _ in
            let p = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: true)
            p.allowsMultipleSelection = true; p.delegate = self
            self.present(p, animated: true)
        })
        a.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        over(a)
    }
    private func over(_ v: UIViewController) {
        v.popoverPresentationController?.sourceView = view
        v.popoverPresentationController?.sourceRect = CGRect(x: view.bounds.midX, y: view.bounds.maxY - 80, width: 1, height: 1)
        present(v, animated: true)
    }
    /// Picked files are only lent for a moment, so each moves to a folder of its own until it is uploaded.
    static func take(_ u: URL, name: String? = nil) -> URL? {
        let dir = picked.appendingPathComponent(UUID().uuidString, isDirectory: true), to = dir.appendingPathComponent(name ?? u.lastPathComponent)
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            do { try FileManager.default.moveItem(at: u, to: to) } catch { try FileManager.default.copyItem(at: u, to: to) }
            return to
        } catch { return nil }
    }
    func chosen(_ u: [URL]) { if !u.isEmpty { act(rust(6, Data(u.map { $0.absoluteString }.joined(separator: "\n").utf8))) } }

    func documentPicker(_ p: UIDocumentPickerViewController, didPickDocumentsAt u: [URL]) { chosen(u.compactMap { Main.take($0) }) }
    func picker(_ p: PHPickerViewController, didFinishPicking r: [PHPickerResult]) {
        p.dismiss(animated: true)
        if r.isEmpty { return }
        let wait = UIAlertController(title: "Getting \(r.count == 1 ? "it" : "them") from Photos...", message: nil, preferredStyle: .alert)
        let all = DispatchGroup(), lock = NSLock()
        var got = [Int: URL]()
        for (i, x) in r.enumerated() {
            let p = x.itemProvider
            guard let t = p.registeredTypeIdentifiers.first(where: { UTType($0).map { $0.conforms(to: .image) || $0.conforms(to: .movie) } ?? false }) else { continue }
            all.enter()
            p.loadFileRepresentation(forTypeIdentifier: t) { u, _ in
                if let u = u, let k = Main.take(u) { lock.lock(); got[i] = k; lock.unlock() }
                all.leave()
            }
        }
        let show = { self.present(wait, animated: false) { all.notify(queue: .main) { wait.dismiss(animated: false) {
            self.chosen(got.sorted { $0.key < $1.key }.map { $0.value })
            if got.count < r.count { self.tell("\(r.count - got.count) could not be read from Photos.") }
        } } } }
        if let c = p.transitionCoordinator { c.animate(alongsideTransition: nil) { _ in show() } } else { DispatchQueue.main.asyncAfter(deadline: .now() + 0.6, execute: show) }
    }
    func tell(_ s: String) {
        let a = UIAlertController(title: s, message: nil, preferredStyle: .alert)
        a.addAction(UIAlertAction(title: "OK", style: .default))
        present(a, animated: true)
    }
    /// The file is already in Files > On My iPhone > Free Cloud; this offers Photos, AirDrop and the rest.
    func saved(_ u: URL) {
        #if TEST
        Steps.saved = u
        #else
        if presentedViewController == nil, UIApplication.shared.applicationState == .active { over(UIActivityViewController(activityItems: [u], applicationActivities: nil)) }
        #endif
    }

    // ------------------------------------------------------------ text boxes

    /// Kind: 0 text, 1 secret, 2 number, 3 search.
    func place(_ id: Int, _ r: CGRect, _ kind: Int, _ hint: String, _ text: String) {
        let t = boxes[id] ?? {
            let t = UITextField()
            t.tag = id; t.delegate = self
            t.textColor = color(0xfff1f5f9); t.tintColor = color(0xff5865f2); t.font = .systemFont(ofSize: 15)
            t.autocorrectionType = .no; t.autocapitalizationType = kind == 0 ? .sentences : .none; t.spellCheckingType = .no
            t.smartQuotesType = .no; t.smartDashesType = .no; t.smartInsertDeleteType = .no
            t.isSecureTextEntry = kind == 1; t.keyboardType = kind == 2 ? .numberPad : .default
            t.returnKeyType = kind == 3 ? .search : .done
            if kind == 3 { t.clearButtonMode = .whileEditing }
            t.leftView = UIView(frame: CGRect(x: 0, y: 0, width: 14, height: 1)); t.leftViewMode = .always
            t.isHidden = true
            t.addTarget(self, action: #selector(typed), for: .editingChanged)
            boxes[id] = t; view.addSubview(t)
            return t
        }()
        if t.frame != r { t.frame = r }
        if t.placeholder != hint { t.attributedPlaceholder = NSAttributedString(string: hint, attributes: [.foregroundColor: color(0xff64748b)]) }
        if t.isHidden { t.isHidden = false; t.text = text; if kind == 3 { t.becomeFirstResponder() } }
    }
    func hide(but seen: Set<Int>) { for (i, t) in boxes where !seen.contains(i) && !t.isHidden { t.resignFirstResponder(); t.isHidden = true } }
    @objc func typed(_ t: UITextField) { var o = Out(); o.int(t.tag); o.d.append(Data((t.text ?? "").utf8)); rust(3, o.d); screen.setNeedsDisplay() }
    func textFieldShouldReturn(_ t: UITextField) -> Bool { t.resignFirstResponder(); return true }
}

// ---------------------------------------------------------------- painting

final class Screen: UIView {
    weak var main: Main?
    private var finger: UITouch?
    #if TEST
    var texts = [(String, CGPoint)]()
    #endif

    init() { super.init(frame: .zero); backgroundColor = color(0xff0b0d13); contentMode = .redraw }
    required init?(coder: NSCoder) { fatalError() }

    override func draw(_ rect: CGRect) {
        guard let main = main, let g = UIGraphicsGetCurrentContext() else { return }
        let now = stamp()
        var q = Out()
        q.float(bounds.width); q.float(bounds.height); q.float(safeAreaInsets.top); q.float(max(safeAreaInsets.bottom, main.keyboard)); q.long(now); q.int(TimeZone.current.secondsFromGMT())
        let r = rust(1, q.d)
        if r.isEmpty { return }
        var b = In(r), fields = [() -> Void](), seen = Set<Int>()
        let flags = b.byte()
        #if TEST
        texts = []
        #endif
        g.setLineCap(.round)
        while b.left > 0 {
            let op = b.byte()
            if op == 6 { g.restoreGState(); continue }
            if op == 8 {
                let id = b.byte(), f = CGRect(x: b.float(), y: b.float(), width: b.float(), height: b.float()), kind = b.byte(), hint = b.text(), text = b.text()
                seen.insert(id); fields.append { main.place(id, f, kind, hint, text) }
                continue
            }
            let x = b.float(), y = b.float(), w = b.float()
            if op == 4 {        // icon: line pieces on a 24 grid
                g.setStrokeColor(color(b.int()).cgColor); g.setLineWidth(2 * w)
                for _ in 0..<(b.int() / 4) { g.move(to: CGPoint(x: x + b.float() * w, y: y + b.float() * w)); g.addLine(to: CGPoint(x: x + b.float() * w, y: y + b.float() * w)) }
                g.strokePath()
                continue
            }
            let h = b.float()
            switch op {
            case 5: g.saveGState(); g.clip(to: CGRect(x: x, y: y, width: w, height: h))
            case 3:
                let c = b.int(), how = b.byte(), s = b.text() as NSString
                let font = UIFont.systemFont(ofSize: h, weight: how & 1 == 1 ? .semibold : .regular), p = NSMutableParagraphStyle()
                p.lineBreakMode = .byTruncatingTail
                let a: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color(c), .paragraphStyle: p]
                let wide = min(ceil(s.size(withAttributes: a).width) + 1, max(w, 0)), left = x - (how >> 1 == 0 ? 0 : how >> 1 == 1 ? wide / 2 : wide)
                s.draw(in: CGRect(x: left, y: y - (font.ascender - font.descender) / 2, width: wide, height: ceil(font.lineHeight) + 1), withAttributes: a)
                #if TEST
                texts.append((s as String, CGPoint(x: left + min(4, wide / 2), y: y)))
                #endif
            case 7:
                let c = b.int(), s = b.text() as NSString
                s.draw(in: CGRect(x: x, y: y, width: w, height: 400), withAttributes: [.font: UIFont.systemFont(ofSize: h), .foregroundColor: color(c)])
                #if TEST
                texts.append((s as String, CGPoint(x: x, y: y)))
                #endif
            default:
                let round = b.float(), c = color(b.int()), edge: CGFloat = op == 1 ? 0 : 0.5
                let f = CGRect(x: x + edge, y: y + edge, width: w - 2 * edge, height: h - 2 * edge)
                if f.width <= 0 || f.height <= 0 { break }
                let k = max(0, min(round, f.width / 2, f.height / 2))
                g.addPath(CGPath(roundedRect: f, cornerWidth: k, cornerHeight: k, transform: nil))
                if op == 1 { g.setFillColor(c.cgColor); g.fillPath() } else { g.setStrokeColor(c.cgColor); g.setLineWidth(1); g.strokePath() }
            }
        }
        DispatchQueue.main.async {
            for f in fields { f() }
            main.hide(but: seen)
            UIApplication.shared.isIdleTimerDisabled = flags & 4 != 0
            if flags & 1 != 0 { self.setNeedsDisplay() }
        }
        if flags & 3 == 2 { DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in self?.setNeedsDisplay() } }
    }

    func touch(_ k: Int, _ p: CGPoint) { var o = Out(); o.int(k); o.float(p.x); o.float(p.y); o.long(stamp()); main?.act(rust(2, o.d)) }
    override func touchesBegan(_ t: Set<UITouch>, with e: UIEvent?) { if finger == nil, let f = t.first { finger = f; touch(0, f.location(in: self)) } }
    override func touchesMoved(_ t: Set<UITouch>, with e: UIEvent?) { if let f = finger, t.contains(f) { touch(1, f.location(in: self)) } }
    override func touchesEnded(_ t: Set<UITouch>, with e: UIEvent?) { if let f = finger, t.contains(f) { finger = nil; touch(2, f.location(in: self)) } }
    override func touchesCancelled(_ t: Set<UITouch>, with e: UIEvent?) { if let f = finger, t.contains(f) { finger = nil; touch(3, f.location(in: self)) } }
}
