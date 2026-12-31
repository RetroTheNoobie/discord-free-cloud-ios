"""Tiny fake Discord for tests: python mock.py PORT [flaky]. Strict about the things the real one is strict about."""
import http.server, json, sys, threading, re, itertools

PORT, FLAKY, SLOW = int(sys.argv[1]), "flaky" in sys.argv, "slow" in sys.argv
TOKEN = "test-token-test-token-test"
GUILD = "123456789012345678"
lock = threading.Lock()
ids = itertools.count(1400000000000000000, 4194304)
hits = itertools.count(1)
chans = [{"id": "111", "type": 4, "name": "dfc-index", "permission_overwrites": [{"id": "9", "type": 0, "name": "dfc-data"}]},
         {"id": "112", "type": 0, "name": "g\u00e9n\u00e9ral \"x\" }]", "topic": None, "permission_overwrites": []}]
msgs, blobs, nonces = {}, {}, {}


class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass

    def send(self, code, obj=None, raw=None, hdr={}):
        b = raw if raw is not None else (b"" if obj is None else json.dumps(obj).encode())
        self.send_response(code)
        for k, v in hdr.items(): self.send_header(k, v)
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def go(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        v, p = self.command, self.path
        if p == "/_stats": return self.send(200, {c["name"]: len(msgs.get(c["id"], [])) for c in chans if c["type"] == 0})
        if p == "/_corrupt":
            for k in blobs: blobs[k] = blobs[k][:20] + bytes([blobs[k][20] ^ 1]) + blobs[k][21:]
            return self.send(200, {})
        if FLAKY:
            n = next(hits)
            if n % 7 == 0: return self.send(429, {"message": "slow", "retry_after": 0.3, "global": False}, hdr={"Retry-After": "1"})
            if n % 11 == 0: return self.send(502, raw=b"<html>bad gateway")
            if n % 13 == 0: self.close_connection = True; return
        m = re.fullmatch(r"/cdn/(\d+)\?ex=1&is=2&", p)
        if m:
            if self.headers.get("Authorization"): return self.send(400, {"message": "token leaked to CDN"})
            return self.send(200, raw=blobs[m[1]]) if m[1] in blobs else self.send(404, {})
        if self.headers.get("Authorization") != "Bot " + TOKEN: return self.send(401, {"message": "401: Unauthorized", "code": 0})
        if not (self.headers.get("User-Agent") or "").startswith("DiscordBot ("): return self.send(403, {})
        with lock:
            if p == "/api/users/@me": return self.send(200, {"id": "5", "username": "storage-bot"})
            if p == f"/api/guilds/{GUILD}": return self.send(200, {"id": GUILD, "name": "Gäbe's \u2728 server"})
            if p.startswith("/api/guilds/"):
                if p != f"/api/guilds/{GUILD}/channels": return self.send(404, {"message": "Unknown Guild"})
                if v == "GET": return self.send(200, chans)
                c = dict(json.loads(body), id=str(next(ids)), permission_overwrites=[])
                chans.append(c); return self.send(201, c)
            m = re.fullmatch(r"/api/channels/(\d+)/messages(?:/(\d+))?(?:\?limit=(\d+)(?:&before=(\d+))?)?", p)
            if not m: return self.send(404, {})
            ch, mid, limit, before = m.groups()
            l = msgs.setdefault(ch, [])
            if v == "POST": return self.post(ch, l, body)
            if mid:
                x = next((x for x in l if x["id"] == mid), None)
                if not x: return self.send(404, {"message": "Unknown Message", "code": 10008})
                if v == "DELETE": l.remove(x); return self.send(204)
                return self.send(200, x)
            r = [x for x in reversed(l) if not before or int(x["id"]) < int(before)][:int(limit)]
            return self.send(200, r)

    def post(self, ch, l, body):
        if SLOW and len(body) > 1000: threading.Event().wait(.5)
        ct = self.headers["Content-Type"]; i = str(next(ids)); att = []
        if ct == "application/json": j = json.loads(body)
        else:
            b = b"--" + re.fullmatch(r"multipart/form-data; boundary=(\w+)", ct)[1].encode()
            assert body.startswith(b + b"\r\n") and body.endswith(b"\r\n" + b + b"--\r\n")
            parts = body[len(b) + 2:-(len(b) + 6)].split(b"\r\n" + b + b"\r\n")
            assert len(parts) == 2 and b'name="payload_json"' in parts[0] and b'name="files[0]"; filename=' in parts[1]
            j = json.loads(parts[0].split(b"\r\n\r\n", 1)[1]); data = parts[1].split(b"\r\n\r\n", 1)[1]
            if len(data) > 10 << 20: return self.send(413, {"message": "Request entity too large"})
            blobs[i] = data
            att = [{"id": i, "filename": "p.bin", "size": len(data), "url": f"http://127.0.0.1:{PORT}/cdn/{i}?ex=1&is=2&"}]
        if len(j["content"]) > 2000: return self.send(400, {"message": "Must be 2000 or fewer in length."})
        if j.get("enforce_nonce"):
            assert len(j["nonce"]) <= 25
            if j["nonce"] in nonces: return self.send(200, nonces[j["nonce"]])
        x = {"id": i, "channel_id": ch, "author": {"id": "5", "content": "decoy \\\" {["}, "content": j["content"], "attachments": att}
        if j.get("nonce"): nonces[j["nonce"]] = x
        l.append(x); self.send(200, x)

    do_GET = do_POST = do_DELETE = go


http.server.ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
