"""Phone app tests on a PC: the app's Rust and Core.java, plus the PC app's check.exe, against the fake Discord.
Usage: python run.py DESK_CLASSES DFC_DLL CHECK_EXE SHOTS_DIR [part...]   parts: files, flaky, stop, look (all at once by default)"""
import subprocess, sys, os, shutil, tempfile, urllib.request, json, time, hashlib, socket
HERE = os.path.dirname(os.path.abspath(__file__)); PC = HERE + "/../../pc/test/"
DESK, DLL, CHECK, OUT = map(os.path.abspath, sys.argv[1:5]); WHAT = sys.argv[5:]; os.makedirs(OUT, exist_ok=True)
if len(WHAT) != 1:
    ps = [(w, subprocess.Popen([sys.executable, "-X", "utf8", __file__, *sys.argv[1:5], w], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)) for w in WHAT or ["files", "flaky", "stop", "look"]]
    bad = 0
    for w, p in ps: out = p.communicate()[0].decode("utf-8", "replace"); bad += p.returncode != 0; print(f"== {w} (exit {p.returncode})\n{out}")
    print("ALL PASSED" if not bad else f"{bad} PARTS FAILED"); sys.exit(bad > 0)
W = WHAT[0]; T, G, P = "test-token-test-token-test", "123456789012345678", "correct horse é"; M = 8 << 20
with socket.socket() as s: s.bind(("127.0.0.1", 0)); PORT = s.getsockname()[1]
srv = subprocess.Popen([sys.executable, PC + "mock.py", str(PORT)] + {"flaky": ["flaky"], "stop": ["slow"]}.get(W, []), stderr=subprocess.PIPE)
d = tempfile.mkdtemp().replace("\\", "/"); os.mkdir(d + "/pc"); shutil.copy(CHECK, d + "/pc/check.exe"); API = f"http://127.0.0.1:{PORT}/api"; fails = 0
def app(*a): open(d + "/steps", "w", encoding="utf-8", newline="\n").write("\n".join(a)); r = subprocess.run(["java", "-Xshare:auto", "-XX:TieredStopAtLevel=1", "-cp", DESK, "dfc.cloud.Desk", DLL, API, d + "/link", d + "/steps"], capture_output=True, timeout=100); return r.returncode, (r.stdout + r.stderr).decode("utf-8", "replace")
def pc(*a): r = subprocess.run([d + "/pc/check.exe", *a], env=dict(os.environ, DFC_API=API), capture_output=True, timeout=100); return r.returncode, (r.stdout + r.stderr).decode("utf-8", "replace")
def web(p): return json.load(urllib.request.urlopen(f"http://127.0.0.1:{PORT}{p}", timeout=20))
def check(n, ok, extra=""):
    global fails; fails += not ok; print(("ok   " if ok else "FAIL ") + n, "" if ok else extra, flush=True)
def h(p): return hashlib.sha256(open(p, "rb").read()).digest() if os.path.exists(p) else None
def mk(n, s): p = f"{d}/{n}"; open(p, "wb").write(os.urandom(s)); return p
def link(t=T, g=G, p=P): return ["tap:Set up bot & server", f"type:0:{t}", f"type:1:{g}", f"type:2:{p}", "tap:Connect", "wait"]
def end(): s = web("/_stats"); return s.get("dfc-index", 0), s.get("dfc-data", 0)
try:
    for _ in range(100):
        try: web("/_stats"); break
        except OSError: time.sleep(.1)
    if W in ("files", "flaky"):
        fs = {n: mk(n, s) for n, s in {"empty.txt": 0, "one.bin": 1, "exact.bin": M, "big ünï 日本.bin": 2 * M + 12345}.items()}
        r = app(*link(t="x" * 30), "text"); check("bad token refused", "rejected the bot token" in r[1], r)
        r = app(*link(g=G[:-1] + "9"), "text"); check("bad server refused", "Not found" in r[1], r)
        r = app(*link(p="short"), "text"); check("short password refused", "8 characters" in r[1], r)
        r = app(*link(), "text"); check("connects, shows the server", "Gäbe's ✨ server | Online" in r[1] and os.path.exists(d + "/link"), r)
        r = app("wait", "at:-44,-128", "tap:Upload files", "pick:" + "|".join(fs.values()), "wait", "text"); check("uploads", "asks 2" in r[1] and "4 files, 0 folders" in r[1], r)
        r = pc("connect", T, G, P); check("PC app opens the same storage", r[0] == 0, r)
        r = pc("load"); check("PC app lists the phone's files", all(f"file|{n}|{os.path.getsize(p)}|" in r[1] for n, p in fs.items()), r)
        a = ["load"]
        for i, n in enumerate(fs): a += ["+", "get", n, f"{d}/p{i}"]
        r = pc(*a); check("PC app reads them, same bytes", all(h(f"{d}/p{i}") == h(p) for i, p in enumerate(fs.values())), r)
        x = mk("from pc.mkv", M + 77); r = pc("load", "+", "up", x, "", "+", "mkdir", "Trip/", "+", "text", "Trip/nöte.txt", "hi"); check("PC app adds more", r[0] == 0, r)
        for i, (n, p) in enumerate([*fs.items(), ("from pc.mkv", x)]):
            r = app("wait", "tap:Files", "tap:" + n, "text", "at:80,-160", f"save:{d}/o{i}", "wait", "text")
            check(f"phone downloads {n!a}, same bytes", "asks 3 " + n in r[1] and h(f"{d}/o{i}") == h(p), r)
        r = app("wait", "tap:Files", "tap:Trip", "text", "at:-44,-128", "tap:New folder", "type:3:Day 1", "tap:Create", "wait", "text", "back", "back", "back")
        check("folders: open, create inside, back", "nöte.txt" in r[1] and "Day 1" in r[1] and r[1].split()[-3:] == ["stays", "stays", "leaves"], r)
        r = app("wait", "tap:Files", "at:-26,60", "type:4:NÖT", "text"); check("search finds inside folders", "nöte.txt" in r[1] and "exact.bin" not in r[1], r)
        r = app("wait", "tap:Settings", "tap:Change", "type:2:wrong password", "tap:Connect", "wait", "text"); check("wrong password", "Wrong password" in r[1], r)
        r = app("wait", "text"); check("old link kept", "Online" in r[1] and "6 files, 2 folders" in r[1], r)
        r = app("wait", "pick:" + d + "/nope", "wait", "text"); check("missing file reported", "Cannot open" in r[1], r)
        if W == "files":
            web("/_corrupt"); r = app("wait", "tap:Files", "tap:exact.bin", "at:80,-160", f"save:{d}/bad", "wait", "text"); check("tampering found, no file left", "damaged" in r[1] and not os.path.exists(d + "/bad"), r)
        for n in ["Trip", *fs, "from pc.mkv"]:
            r = app("wait", "tap:Files", *(["at:-20,155"] if n == "Trip" else ["tap:" + n]), "tap:Delete", "text", "tap:Delete", "wait", "text"); check(f"deletes {n!a}", f"Delete {n}?" in r[1], r)
        check("nothing left behind", end() == (0, 0), end())
        r = app("wait", "tap:Settings", "tap:Disconnect this phone", "tap:Disconnect", "text"); check("disconnect forgets", not os.path.exists(d + "/link") and "Setup needed" in r[1], r)
    if W == "stop":
        p = mk("long.bin", 9 * M); check("connects", "Online" in app(*link(), "text")[1])
        r = app("wait", "pick:" + p, "sleep:1500", "tap:Transfers", "text", "at:-41,156", "wait", "text"); check("stopped upload cleans up", "Uploading" in r[1] and "Stopped." in r[1] and "Failed" in r[1] and end() == (0, 0), (r, end()))
        r = app("wait", "pick:" + p, "wait", "text"); check("then uploads", "1 file," in r[1], r)
        srv.kill(); srv.wait(); r = app("wait", "text"); check("no server is reported", "No connection" in r[1] and "Offline" in r[1], r)
    if W == "look":
        S = lambda n: f"shot:{OUT}/{n}.png"
        r = app(S("1-first"), "tap:Set up bot & server", S("2-setup"), "size:360,640,280", S("3-setup-small")); check("first screens", r[0] == 0 and "MISSING" not in r[1], r)
        app(*link()); r = pc("connect", T, G, P); names = ["Holiday 2026.mp4", "Report final.pdf", "mixtape.flac", "sunset.jpg", "backup.zip", "main.rs", "notes.txt", "a very long file name that will not fit on one line of a phone.docx"]
        a = ["load", "+", "mkdir", "Photos/", "+", "text", "Photos/cat.png", "x" * 900]
        for i, n in enumerate(names * 2): a += ["+", "text", n if i < 8 else "old " + n, "x" * (i * 211 + 5)]
        r = pc(*a); check("seeds", r[0] == 0, r); b = mk("clip.mp4", 3 * M)
        r = app("wait", S("4-home"), "drag:600,200", S("5-home-scrolled"), "at:-44,-128", S("6-add"), "back", "tap:Files", S("7-files"), "drag:700,100", S("8-files-end"), "tap:Files", "tap:old notes.txt", S("9-item"), "tap:Delete", S("10-delete"), "back", "pick:" + b, "sleep:40", "tap:Transfers", S("11-transfer"), "wait", "tap:Settings", S("12-settings"), "size:320,480,0", "tap:Home", S("13-tiny"))
        check("tour", r[0] == 0 and "MISSING" not in r[1], r)
finally:
    srv.kill(); e = srv.stderr.read().decode(); shutil.rmtree(d, ignore_errors=True)
    if any(x in e for x in ("AssertionError", "KeyError", "TypeError", "ValueError", "AttributeError")): print(e[-3000:]); fails += 1
print("FAILURES:", fails); sys.exit(fails > 0)
