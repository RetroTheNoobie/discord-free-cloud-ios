package dfc.cloud;

import java.io.*;
import java.net.*;
import java.nio.ByteBuffer;
import java.security.SecureRandom;
import java.util.Arrays;
import javax.crypto.Cipher;
import javax.crypto.spec.*;

/** The bridge to Rust, and the services that need no Android classes, so it also runs on a desktop for tests. */
final class Core {
    /** 0 start (api, settings), 1 draw, 2 touch, 3 text box changed, 4 Back, 5 do the queued work, 6 files picked, 7 transfer progress, 8 save target picked. */
    static native byte[] rust(int op, byte[] in);

    /** What only the phone can do: 4 open source, 5 read it, 6 close it, 7 open target, 8 write to it, 9 repaint, 10 keep settings, 11 close target. */
    interface Phone { byte[] up(int op, byte[] in) throws Exception; }
    static Phone phone;
    static volatile boolean stop;
    static final byte[] NONE = new byte[0];

    /** Called by Rust. Null means it failed. */
    static byte[] up(int op, byte[] in) {
        try {
            if (op == 1) return http(ByteBuffer.wrap(in));
            if (op == 2) return gcm(in);
            if (op == 3) { byte[] b = new byte[ByteBuffer.wrap(in).getInt()]; new SecureRandom().nextBytes(b); return b; }
            return phone.up(op, in);
        } catch (Exception | OutOfMemoryError e) { return null; }
    }

    static byte[] utf(String s) { try { return s.getBytes("UTF-8"); } catch (IOException e) { throw new RuntimeException(e); } }
    static String str(byte[] b, int at, int n) { try { return new String(b, at, n, "UTF-8"); } catch (IOException e) { throw new RuntimeException(e); } }
    static String str(ByteBuffer b) { int n = b.getInt(); String s = str(b.array(), b.position(), n); b.position(b.position() + n); return s; }

    /** In: encrypt?, key(32), aad length and bytes, then nonce(12) | text | tag(16). Out: the same three, done in place. */
    static byte[] gcm(byte[] in) throws Exception {
        int at = 34 + in[33], n = in.length - at;
        if (in[0] == 1) { byte[] r = new byte[12]; new SecureRandom().nextBytes(r); System.arraycopy(r, 0, in, at, 12); }
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(in[0] == 1 ? Cipher.ENCRYPT_MODE : Cipher.DECRYPT_MODE, new SecretKeySpec(in, 1, 32, "AES"), new GCMParameterSpec(128, Arrays.copyOfRange(in, at, at + 12)));
        c.updateAAD(in, 34, in[33]);
        byte[] out = Arrays.copyOfRange(in, at, at + n);
        c.doFinal(in, at + 12, in[0] == 1 ? n - 28 : n - 12, out, 12);
        return out;
    }

    static byte[] answer(int code, int wait, byte[] body, int n) {
        byte[] r = new byte[8 + n];
        ByteBuffer.wrap(r).putInt(code).putInt(wait);
        System.arraycopy(body, 0, r, 8, n);
        return r;
    }

    static void progress(long n) throws Exception { rust(7, ByteBuffer.allocate(8).putLong(n).array()); phone.up(9, NONE); }

    /** One request. Code 0 means no answer. An API answer is always read to its end: it may name a message that Stop has to clean up. */
    static byte[] http(ByteBuffer b) throws Exception {
        String verb = str(b), url = str(b), type = str(b), token = str(b);
        int from = b.position(), n = b.remaining();
        boolean api = !token.isEmpty();
        stop = false;
        HttpURLConnection c = null;
        try {
            c = (HttpURLConnection) new URL(url).openConnection();
            c.setConnectTimeout(30000); c.setReadTimeout(60000);
            c.setRequestMethod(verb);
            c.setRequestProperty("User-Agent", "DiscordBot (https://localhost, 1.0)");
            c.setRequestProperty("Accept-Encoding", "identity");
            if (api) c.setRequestProperty("Authorization", "Bot " + token);
            if (n > 0) {
                c.setRequestProperty("Content-Type", type);
                c.setDoOutput(true); c.setFixedLengthStreamingMode(n);
                OutputStream o = c.getOutputStream();
                for (int i = 0; i < n; i += 131072) {
                    if (stop) { c.disconnect(); return answer(0, 0, NONE, 0); }
                    o.write(b.array(), from + i, Math.min(131072, n - i));
                    if (n > 262144) progress(Math.min(i + 131072, n));
                }
                o.close();
            }
            int code = c.getResponseCode(), wait = 2;
            if (code == 429) try { wait = (int) Math.ceil(Double.parseDouble(c.getHeaderField("Retry-After"))); } catch (RuntimeException e) { }
            InputStream in = code >= 400 ? c.getErrorStream() : c.getInputStream();
            if (in == null) return answer(code, wait, NONE, 0);
            int want = c.getContentLength(), got = 0;
            if (want > (64 << 20) + 65536) return answer(0, 0, NONE, 0);
            byte[] r = new byte[want >= 0 ? want + 1 : 65536];
            long told = 0;
            for (int g; (g = in.read(r, got, r.length - got)) >= 0; ) {
                if (stop && !api) { c.disconnect(); return answer(0, 0, NONE, 0); }
                got += g;
                if (got == r.length) { if (got > (64 << 20) + 65536) return answer(0, 0, NONE, 0); r = Arrays.copyOf(r, got * 2); }
                if (!api && got - told > 131072) progress(told = got);
            }
            in.close();
            return want >= 0 && got < want ? answer(0, 0, NONE, 0) : answer(code, wait, r, got);
        } catch (HttpRetryException e) {        // 401 while sending a body
            return answer(e.responseCode(), 0, NONE, 0);
        } catch (IOException e) {
            if (c != null) c.disconnect();
            return answer(0, 0, NONE, 0);
        }
    }
}
