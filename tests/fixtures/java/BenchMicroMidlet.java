// SPDX-License-Identifier: GPL-3.0-only
import java.io.ByteArrayOutputStream;
import java.util.Vector;
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.game.LayerManager;
import javax.microedition.lcdui.game.Sprite;
import javax.microedition.lcdui.game.TiledLayer;
import javax.microedition.midlet.MIDlet;

/**
 * Clean-room benchmark MIDlet covering bytecode throughput, synchronized
 * classlib hot paths, GC churn, thread handoff latency, and 240x320 2D scenes.
 */
public class BenchMicroMidlet extends MIDlet {
    public static int completedOps;
    public static int checksum;
    public static int frames;
    public static int pingPongDone;

    private BenchCanvas canvas;

    protected void startApp() {
        if (this.canvas == null) {
            this.canvas = new BenchCanvas();
        }
        Display.getDisplay(this).setCurrent(this.canvas);
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    private static final class BenchCanvas extends Canvas {
        private final int[] computeTable = new int[256];
        private final byte[] block16 = new byte[16];
        private final Object[] liveSet = new Object[128];
        private final Object[] elemPool = new Object[64];
        private final ByteArrayOutputStream baos = new ByteArrayOutputStream(512);
        private final StringBuffer sb = new StringBuffer(256);
        private final Vector vec = new Vector(64);

        private boolean sceneReady;
        private LayerManager layers;
        private TiledLayer tiled;
        private Sprite[] sprites;
        private int[] spriteDx;
        private int[] spriteDy;

        BenchCanvas() {
            for (int i = 0; i < 256; i++) {
                this.computeTable[i] = i * 0x9e3779b9;
            }
            for (int i = 0; i < 16; i++) {
                this.block16[i] = (byte) (i * 13 + 7);
            }
            for (int i = 0; i < 64; i++) {
                this.elemPool[i] = new Integer(i);
            }
        }

        private void ensureScene() {
            if (this.sceneReady) {
                return;
            }
            // Build a 64x16 tileset (4 16x16 tiles) using RGB data.
            int[] tileRgb = new int[64 * 16];
            for (int y = 0; y < 16; y++) {
                for (int x = 0; x < 64; x++) {
                    int tile = x >> 4;
                    int lx = x & 15;
                    int border = (lx == 0 || y == 0) ? 0x20 : 0x00;
                    int base;
                    if (tile == 0) {
                        base = 0xff204060;
                    } else if (tile == 1) {
                        base = 0xff285040;
                    } else if (tile == 2) {
                        base = 0xff384868;
                    } else {
                        base = 0xff483858;
                    }
                    tileRgb[y * 64 + x] = base + (border << 16) + (border << 8);
                }
            }
            Image tileImg = Image.createRGBImage(tileRgb, 64, 16, false);

            // Build a 32x16 sprite sheet (2 16x16 frames with alpha).
            int[] spriteRgb = new int[32 * 16];
            for (int y = 0; y < 16; y++) {
                for (int x = 0; x < 32; x++) {
                    int lx = x & 15;
                    int dx = lx - 8;
                    int dy = y - 8;
                    if (dx * dx + dy * dy <= 36) {
                        spriteRgb[y * 32 + x] = (x < 16) ? 0xffe06020 : 0xff20c0e0;
                    } else {
                        spriteRgb[y * 32 + x] = 0x00000000;
                    }
                }
            }
            Image spriteImg = Image.createRGBImage(spriteRgb, 32, 16, true);

            this.layers = new LayerManager();
            this.tiled = new TiledLayer(15, 20, tileImg, 16, 16);
            for (int r = 0; r < 20; r++) {
                for (int c = 0; c < 15; c++) {
                    this.tiled.setCell(c, r, ((r + c) & 3) + 1);
                }
            }
            this.sprites = new Sprite[16];
            this.spriteDx = new int[16];
            this.spriteDy = new int[16];
            for (int i = 0; i < 16; i++) {
                Sprite s = new Sprite(spriteImg, 16, 16);
                s.setPosition((i * 19) % 216, (i * 29) % 296);
                this.sprites[i] = s;
                this.spriteDx[i] = ((i & 1) == 0) ? 2 : -2;
                this.spriteDy[i] = ((i & 2) == 0) ? 3 : -3;
                this.layers.append(s);
            }
            this.layers.append(this.tiled);
            this.sceneReady = true;
        }

        protected void paint(Graphics g) {
            if (!this.sceneReady) {
                g.setColor(0x00101820);
                g.fillRect(0, 0, getWidth(), getHeight());
                frames++;
                return;
            }
            int w = getWidth();
            int h = getHeight();
            for (int i = 0; i < this.sprites.length; i++) {
                Sprite s = this.sprites[i];
                int nx = s.getX() + this.spriteDx[i];
                int ny = s.getY() + this.spriteDy[i];
                if (nx < 0 || nx > w - 16) {
                    this.spriteDx[i] = -this.spriteDx[i];
                    nx = s.getX() + this.spriteDx[i];
                }
                if (ny < 0 || ny > h - 16) {
                    this.spriteDy[i] = -this.spriteDy[i];
                    ny = s.getY() + this.spriteDy[i];
                }
                s.setPosition(nx, ny);
                s.nextFrame();
            }
            this.layers.paint(g, 0, 0);
            g.setColor(0x00101010);
            g.fillRect(0, 0, w, 16);
            g.setColor(0x00ffffff);
            g.drawString("KILOX 2D BENCH", 4, 2, Graphics.TOP | Graphics.LEFT);
            frames++;
        }

        protected void keyPressed(int keyCode) {
            if (keyCode == 49) {
                runComputeAluArray();
            } else if (keyCode == 50) {
                runSyncBaos();
            } else if (keyCode == 51) {
                runSyncStringBuffer();
            } else if (keyCode == 52) {
                runSyncVector();
            } else if (keyCode == 53) {
                runGcChurn();
            } else if (keyCode == 54) {
                runSchedulerPingPong();
            } else if (keyCode == 55) {
                ensureScene();
                repaint();
            }
        }

        private void runComputeAluArray() {
            int[] table = this.computeTable;
            int acc = checksum;
            for (int round = 0; round < 200; round++) {
                for (int i = 0; i < 256; i++) {
                    int v = table[i];
                    v = ((v ^ (v >>> 13)) * 1103515245 + 12345) ^ table[(i + 17) & 255];
                    table[i] = v;
                    acc += v;
                }
            }
            checksum = acc;
            completedOps++;
        }

        private void runSyncBaos() {
            ByteArrayOutputStream out = this.baos;
            byte[] block = this.block16;
            int acc = checksum;
            for (int round = 0; round < 16; round++) {
                out.reset();
                for (int i = 0; i < 256; i++) {
                    out.write(i ^ round);
                }
                for (int j = 0; j < 16; j++) {
                    out.write(block, 0, 16);
                }
                byte[] bytes = out.toByteArray();
                acc += bytes.length + (bytes[round] & 0xff);
            }
            checksum = acc;
            completedOps++;
        }

        private void runSyncStringBuffer() {
            StringBuffer buf = this.sb;
            int acc = checksum;
            for (int round = 0; round < 16; round++) {
                buf.setLength(0);
                for (int i = 0; i < 128; i++) {
                    buf.append((char) ('A' + ((i + round) & 15)));
                }
                for (int j = 0; j < 16; j++) {
                    buf.append(j + round);
                }
                for (int k = 0; k < 8; k++) {
                    buf.append("xy");
                }
                String s = buf.toString();
                acc += s.length() + s.charAt(round & 15);
            }
            checksum = acc;
            completedOps++;
        }

        private void runSyncVector() {
            Vector v = this.vec;
            Object[] pool = this.elemPool;
            int acc = checksum;
            for (int round = 0; round < 32; round++) {
                v.removeAllElements();
                for (int i = 0; i < 64; i++) {
                    v.addElement(pool[i]);
                }
                int n = v.size();
                for (int i = 0; i < n; i++) {
                    acc += ((Integer) v.elementAt(i)).intValue();
                }
            }
            checksum = acc;
            completedOps++;
        }

        private void runGcChurn() {
            Object[] live = this.liveSet;
            if (live[0] == null) {
                for (int i = 0; i < live.length; i++) {
                    live[i] = new byte[64];
                }
            }
            int acc = checksum;
            for (int i = 0; i < 1024; i++) {
                byte[] tmp = new byte[128];
                tmp[0] = (byte) i;
                StringBuffer tmpBuf = new StringBuffer(16);
                tmpBuf.append(i);
                acc += tmp[0] + tmpBuf.length();
                if ((i & 31) == 0) {
                    live[(i >> 5) & 127] = tmp;
                }
            }
            checksum = acc;
            completedOps++;
        }

        private void runSchedulerPingPong() {
            final PingPongState state = new PingPongState(100);
            Thread a = new Thread(new PingPongWorker(state, 0));
            Thread b = new Thread(new PingPongWorker(state, 1));
            a.start();
            b.start();
            try {
                a.join();
                b.join();
            } catch (InterruptedException e) {
                // Ignore in clean-room benchmark harness.
            }
            checksum += state.hops;
            pingPongDone++;
            completedOps++;
        }
    }

    private static final class PingPongState {
        final int targetHops;
        int hops;
        int turn;

        PingPongState(int targetHops) {
            this.targetHops = targetHops;
        }
    }

    private static final class PingPongWorker implements Runnable {
        private final PingPongState state;
        private final int id;

        PingPongWorker(PingPongState state, int id) {
            this.state = state;
            this.id = id;
        }

        public void run() {
            synchronized (this.state) {
                while (this.state.hops < this.state.targetHops) {
                    while (this.state.turn != this.id && this.state.hops < this.state.targetHops) {
                        try {
                            this.state.wait();
                        } catch (InterruptedException e) {
                            return;
                        }
                    }
                    if (this.state.hops >= this.state.targetHops) {
                        break;
                    }
                    this.state.hops++;
                    this.state.turn = 1 - this.id;
                    this.state.notify();
                }
                this.state.notifyAll();
            }
        }
    }
}
