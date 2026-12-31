package dfc.cloud;

import java.awt.*;
import java.awt.geom.*;
import java.awt.image.BufferedImage;
import java.io.*;
import java.nio.ByteBuffer;
import java.nio.file.*;
import java.util.*;

/** Runs the app's Rust and Core.java on a PC, with files for the pickers and pictures for the screen.
 *  Usage: Desk DFC_DLL API SETTINGS_FILE STEPS_FILE, one step a line: tap:TEXT  at:X,Y  type:BOX:TEXT  wait  sleep:MS  pick:PATH|PATH  save:PATH  drag:Y0,Y1  back  size:W,H,BOTTOM  shot:PNG  text */
final class Desk implements Core.Phone {
    static float W = 393, H = 852, TOP = 32, BOTTOM = 24;
    static final int Z = 2;
    static volatile boolean busy;
    static String settings; static long clock = 1798502400000L;
    static InputStream src; static RandomAccessFile dst; static String dstName;
    static java.util.List<Object[]> texts = new ArrayList<>();

    public byte[] up(int op, byte[] in) throws Exception {
        String s = op == 4 || op == 7 ? Core.str(in, 0, in.length) : "";
        switch (op) {
            case 4: { File f = new File(s); src = new FileInputStream(f); byte[] n = Core.utf(f.getName()); return ByteBuffer.allocate(8 + n.length).putLong(f.length()).put(n).array(); }
            case 5: return src.readNBytes(ByteBuffer.wrap(in).getInt());
            case 6: src.close(); return Core.NONE;
            case 7: dst = new RandomAccessFile(dstName = s, "rw"); return Core.NONE;
            case 8: { ByteBuffer b = ByteBuffer.wrap(in); dst.seek(b.getLong()); dst.write(in, 8, in.length - 8); return Core.NONE; }
            case 10: Files.write(Paths.get(settings), in); return Core.NONE;
            case 11: dst.close(); if (in[0] == 0) new File(dstName).delete(); return Core.NONE;
        }
        return Core.NONE;
    }
    static void act(byte[] r) throws Exception {
        ByteBuffer b = ByteBuffer.wrap(r);
        while (b.remaining() >= 8) {
            int c = b.getInt(); String s = Core.str(b);
            if (c == 1) { busy = true; new Thread(() -> { Core.rust(5, Core.NONE); busy = false; }).start(); }
            if (c == 6) new File(settings).delete();
            if (c == 7) Core.stop = true;
            if (c >= 2 && c <= 4) System.out.println("asks " + c + " " + s);
        }
    }
    static Color col(int c) { return new Color(c, true); }
    static Font font(float size, boolean bold) { return new Font("Segoe UI", bold ? Font.BOLD : Font.PLAIN, 1).deriveFont(size); }
    static void say(Graphics2D g, float x, float y, float w, float size, int c, int how, String s) {
        g.setFont(font(size, (how & 1) == 1)); g.setColor(col(c));
        FontMetrics m = g.getFontMetrics();
        texts.add(new Object[] { s, x + (how >> 1 == 0 ? 4 : how >> 1 == 1 ? 0 : -4), y });
        if (m.stringWidth(s) > w) { while (s.length() > 0 && m.stringWidth(s + "…") > w) s = s.substring(0, s.length() - 1); s += "…"; }
        g.drawString(s, x - (how >> 1 == 0 ? 0 : (float) m.stringWidth(s) / (how >> 1 == 1 ? 2 : 1)), y + (m.getAscent() - m.getDescent()) / 2f);
    }
    static BufferedImage paint() {
        BufferedImage im = new BufferedImage((int) W * Z, (int) H * Z, BufferedImage.TYPE_INT_RGB);
        Graphics2D g = im.createGraphics();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON); g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_FRACTIONALMETRICS, RenderingHints.VALUE_FRACTIONALMETRICS_ON);
        g.scale(Z, Z); texts.clear();
        byte[] r = Core.rust(1, ByteBuffer.allocate(28).putFloat(W).putFloat(H).putFloat(TOP).putFloat(BOTTOM).putLong(clock).putInt(0).array());
        if (r.length == 0) throw new RuntimeException("Rust drew nothing");
        ByteBuffer b = ByteBuffer.wrap(r); b.get();
        while (b.hasRemaining()) {
            int op = b.get();
            if (op == 6) { g.setClip(null); continue; }
            if (op < 1 || op > 8) throw new RuntimeException("bad shape " + op);
            if (op == 8) { int id = b.get(); float x = b.getFloat(), y = b.getFloat(), w = b.getFloat(), h = b.getFloat(); int k = b.get(); String hint = Core.str(b), t = Core.str(b); say(g, x + 14, y + h / 2, w - 28, 15, t.isEmpty() ? 0xff64748b : 0xfff1f5f9, 0, t.isEmpty() ? hint : k == 1 ? "•".repeat(t.length()) : t); continue; }
            float x = b.getFloat(), y = b.getFloat(), w = b.getFloat();
            if (op == 4) { g.setColor(col(b.getInt())); g.setStroke(new BasicStroke(2 * w, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND)); for (int n = b.getInt() / 4; n > 0; n--) g.draw(new Line2D.Float(x + b.getFloat() * w, y + b.getFloat() * w, x + b.getFloat() * w, y + b.getFloat() * w)); continue; }
            float h = b.getFloat();
            if (op == 5) g.setClip(new Rectangle2D.Float(x, y, w, h));
            else if (op == 3) { int c = b.getInt(), how = b.get(); say(g, x, y, w, h, c, how, Core.str(b)); }
            else if (op == 7) {
                int c = b.getInt(); String s = Core.str(b), line = ""; g.setFont(font(h, false)); float yy = y + h * .6f; FontMetrics m = g.getFontMetrics();
                for (String word : s.split(" ")) { if (m.stringWidth(line + word) > w) { say(g, x, yy, w + 9, h, c, 0, line.trim()); line = ""; yy += h * 1.2f; } line += word + " "; }
                say(g, x, yy, w + 9, h, c, 0, line.trim());
            } else { float q = b.getFloat(); g.setColor(col(b.getInt())); float in = op == 1 ? 0 : .5f; Shape s = new RoundRectangle2D.Float(x + in, y + in, w - 2 * in, h - 2 * in, 2 * q, 2 * q); g.setStroke(new BasicStroke(1)); if (op == 1) g.fill(s); else g.draw(s); }
        }
        return im;
    }
    static void touch(int k, float x, float y) throws Exception { act(Core.rust(2, ByteBuffer.allocate(20).putInt(k).putFloat(x).putFloat(y).putLong(clock).array())); }
    static void tap(float x, float y) throws Exception { paint(); touch(0, x, y); clock += 50; touch(2, x, y); }
    static void idle() throws Exception { for (int i = 0; busy; i++) { if (i > 4000) throw new RuntimeException("stuck"); Thread.sleep(20); } }

    public static void main(String[] a) throws Exception {
        System.setOut(new PrintStream(new FileOutputStream(FileDescriptor.out), true, "UTF-8"));
        System.load(new File(a[0]).getAbsolutePath()); Core.phone = new Desk(); settings = a[2];
        byte[] api = Core.utf(a[1]), s = new File(settings).exists() ? Files.readAllBytes(Paths.get(settings)) : Core.NONE;
        act(Core.rust(0, ByteBuffer.allocate(4 + api.length + s.length).putInt(api.length).put(api).put(s).array()));
        for (String c : new String(Files.readAllBytes(Paths.get(a[3])), "UTF-8").split("\n")) {
            String v = c.substring(c.indexOf(':') + 1);
            clock += 100;
            switch (c.split(":")[0]) {
                case "tap": { paint(); Object[] hit = null; for (Object[] t : texts) if (t[0].equals(v)) hit = t; if (hit == null) { System.out.println("MISSING " + v); break; } tap((float) hit[1], (float) hit[2]); break; }
                case "at": { String[] p = v.split(","); float x = Float.parseFloat(p[0]), y = Float.parseFloat(p[1]); tap(x < 0 ? W + x : x, y < 0 ? H + y : y); break; }
                case "type": { byte[] t = Core.utf(v.substring(2)); Core.rust(3, ByteBuffer.allocate(4 + t.length).putInt(v.charAt(0) - '0').put(t).array()); break; }
                case "wait": idle(); break;
                case "sleep": Thread.sleep(Integer.parseInt(v)); break;
                case "pick": act(Core.rust(6, Core.utf(v.replace('|', '\n')))); break;
                case "save": act(Core.rust(8, Core.utf(v))); break;
                case "drag": { String[] p = v.split(","); float y = Float.parseFloat(p[0]), z = Float.parseFloat(p[1]); touch(0, 200, y); for (int k = 1; k <= 10; k++) { clock += 16; touch(1, 200, y + (z - y) * k / 10); } touch(2, 200, z); for (int k = 0; k < 200; k++) { clock += 16; paint(); } break; }
                case "back": { byte[] r = Core.rust(4, Core.NONE); System.out.println(r.length == 0 ? "leaves" : "stays"); act(r); break; }
                case "size": { String[] p = v.split(","); W = Float.parseFloat(p[0]); H = Float.parseFloat(p[1]); BOTTOM = Float.parseFloat(p[2]); break; }
                case "shot": javax.imageio.ImageIO.write(paint(), "png", new File(v)); break;
                case "text": { paint(); StringBuilder o = new StringBuilder("screen"); for (Object[] t : texts) o.append(" | ").append(t[0]); System.out.println(o); break; }
                default: throw new RuntimeException(c);
            }
        }
        idle(); System.exit(0);
    }
}
