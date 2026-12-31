"""Runs the iOS app in a simulator against the fake Discord; the Android app's Rust and Java then check what it stored.
Usage, on a Mac: python3 ios/test.py SIMULATOR_ID DESK_CLASSES LIBDFC_DYLIB"""
import hashlib, os, subprocess, sys, tempfile, time, urllib.request, json
HERE = os.path.dirname(os.path.abspath(__file__)); SIM, DESK, LIB = sys.argv[1:4]; OUT = HERE + "/out/shots"; os.makedirs(OUT, exist_ok=True)
T, G, P, M, PORT = "test-token-test-token-test", "123456789012345678", "correct horse é", 8 << 20, 18765
API = f"http://127.0.0.1:{PORT}/api"; d = tempfile.mkdtemp(); fails = 0
srv = subprocess.Popen([sys.executable, HERE + "/../pc/test/mock.py", str(PORT)], stderr=subprocess.PIPE)
def steps(a): open(d + "/steps", "w", encoding="utf-8").write("\n".join(a))
def app(*a):
    steps(a); r = subprocess.run(["xcrun", "simctl", "launch", "--console", "--terminate-running-process", SIM, "dfc.cloud"], capture_output=True, timeout=150, env=dict(os.environ, SIMCTL_CHILD_DFC_API=API, SIMCTL_CHILD_DFC_STEPS=d + "/steps"))
    return (r.stdout + r.stderr).decode("utf-8", "replace")
def desk(*a): steps(a); r = subprocess.run(["java", "-Djava.awt.headless=true", "-cp", DESK, "dfc.cloud.Desk", LIB, API, d + "/link", d + "/steps"], capture_output=True, timeout=60); return (r.stdout + r.stderr).decode("utf-8", "replace")
def check(n, ok, extra=""): global fails; fails += not ok; print(("ok   " if ok else "FAIL ") + n, "" if ok else extra, flush=True)
def h(p): return hashlib.sha256(open(p, "rb").read()).digest() if os.path.exists(p) else None
def mk(n, s): p = f"{d}/{n}"; open(p, "wb").write(os.urandom(s)); return p
def stats(): s = json.load(urllib.request.urlopen(f"http://127.0.0.1:{PORT}/_stats")); return s.get("dfc-index", 0), s.get("dfc-data", 0)
S = lambda n: f"shot:{OUT}/{n}.png"
def link(p): return ["tap:Set up bot & server", f"type:0:{T}", f"type:1:{G}", f"type:2:{p}"]
try:
    time.sleep(1)
    a, b = mk("holiday.mp4", 2 * M + 12345), mk("empty.txt", 0); c = mk("from android.bin", M + 7)
    r = app(S("1-first"), *link("short"), S("2-setup"), "tap:Connect", "wait", "text"); check("short password refused", "8 characters" in r, r)
    r = app(*link(P), "tap:Connect", "wait", "text", S("3-home")); check("connects", "Gäbe's ✨ server | Online" in r, r)
    r = app("wait", "text", f"pick:{a}|{b}", "wait", "text", S("4-files")); check("link kept in the Keychain, uploads", "Online" in r.split("\n")[0] + r and "2 files, 0 folders" in r, r)
    r = desk(*link(P), "tap:Connect", "wait", "tap:Files", "tap:holiday.mp4", "at:80,-160", f"save:{d}/o1", "wait", "tap:Files", "pick:" + c, "wait", "text")
    check("Android code reads the iPhone's file, same bytes", h(d + "/o1") == h(a), r)
    r = app("wait", "tap:Files", S("5-list"), "tap:from android.bin", "text", S("6-item"), f"tap:Download (8.0 MB)", "wait", f"saved:{d}/o2", "text"); check("iPhone downloads Android's file, same bytes", h(d + "/o2") == h(c), r)
    r = app("wait", "tap:Files", "add", S("7-add"), "tap:New folder", "type:3:Trip", "tap:Create", "wait", "text", "tap:Transfers", "tap:Settings", S("8-settings")); check("makes a folder", "Trip" in r and "MISSING" not in r, r)
    r = app("wait", "tap:Files", "tap:holiday.mp4", "tap:Delete", "tap:Delete", "wait", "text"); check("deletes", stats() == (3, 2), (stats(), r))
    r = app("wait", "tap:Settings", "tap:Disconnect this phone", "tap:Disconnect", "text"); q = app("text"); check("disconnect forgets", "Setup needed" in r and "Setup needed" in q, r + q)
finally:
    srv.kill(); e = srv.stderr.read().decode()
    if "Error" in e: print(e[-2000:])
print("FAILURES:", fails); sys.exit(fails > 0)
