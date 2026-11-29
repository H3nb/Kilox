// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.game.LayerManager;
import javax.microedition.lcdui.game.TiledLayer;
import javax.microedition.midlet.MIDlet;

/**
 * Original MIDlet proof exercising clean-room classlib TiledLayer + LayerManager
 * rendering, animated tiles, z-ordering, and bounds validation.
 */
public class ClasslibGameMidlet extends MIDlet {
    public int checksPassed;
    private GameScene canvas;

    public ClasslibGameMidlet() {
        this.checksPassed = 0;
    }

    protected void startApp() {
        if (this.canvas == null) {
            this.canvas = new GameScene(this);
        }
        Display.getDisplay(this).setCurrent(this.canvas);
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    public static final class GameScene extends Canvas {
        private final ClasslibGameMidlet owner;
        private final TiledLayer bg;
        private final TiledLayer fg;
        private final LayerManager manager;
        private final int animTile;

        public GameScene(ClasslibGameMidlet owner) {
            this.owner = owner;

            // Build a 4x2 tileset image with two 2x2 tiles:
            // Tile 1 = RED (0xFF0000), Tile 2 = GREEN (0x00FF00)
            Image tileset = Image.createImage(4, 2);
            Graphics tg = tileset.getGraphics();
            tg.setColor(0x00ff0000);
            tg.fillRect(0, 0, 2, 2);
            tg.setColor(0x0000ff00);
            tg.fillRect(2, 0, 2, 2);

            // Build a 2x2 foreground tile image: Tile 1 = BLUE (0x0000FF)
            Image blueTile = Image.createImage(2, 2);
            Graphics bgG = blueTile.getGraphics();
            bgG.setColor(0x000000ff);
            bgG.fillRect(0, 0, 2, 2);

            this.bg = new TiledLayer(2, 2, tileset, 2, 2);
            this.fg = new TiledLayer(1, 1, blueTile, 2, 2);

            int ok = 1;
            if (this.bg.getWidth() != 4
                    || this.bg.getHeight() != 4
                    || this.bg.getColumns() != 2
                    || this.bg.getRows() != 2
                    || this.bg.getCellWidth() != 2
                    || this.bg.getCellHeight() != 2) {
                ok = 0;
            }

            this.bg.fillCells(0, 0, 2, 2, 1);
            this.animTile = this.bg.createAnimatedTile(2);
            if (this.animTile != -1 || this.bg.getAnimatedTile(this.animTile) != 2) {
                ok = 0;
            }
            this.bg.setCell(1, 0, this.animTile);
            this.bg.setCell(0, 1, 0);

            boolean caughtBounds = false;
            try {
                this.bg.setCell(-1, 0, 1);
            } catch (IndexOutOfBoundsException e) {
                caughtBounds = true;
            }
            if (!caughtBounds) {
                ok = 0;
            }

            boolean caughtArg = false;
            try {
                this.bg.fillCells(0, 0, -1, 1, 1);
            } catch (IllegalArgumentException e) {
                caughtArg = true;
            }
            if (!caughtArg) {
                ok = 0;
            }

            this.fg.setCell(0, 0, 1);
            this.fg.setPosition(2, 2);

            this.manager = new LayerManager();
            this.manager.append(this.fg);
            this.manager.append(this.bg);
            if (this.manager.getSize() != 2
                    || this.manager.getLayerAt(0) != this.fg
                    || this.manager.getLayerAt(1) != this.bg) {
                ok = 0;
            }
            this.manager.setViewWindow(0, 0, 4, 4);

            this.owner.checksPassed = ok;
        }

        protected void paint(Graphics g) {
            g.setColor(0x00000000);
            g.fillRect(0, 0, getWidth(), getHeight());
            this.manager.paint(g, 0, 0);
        }

        protected void keyPressed(int keyCode) {
            // Pressing '1' switches the animated tile from GREEN (2) to RED (1).
            if (keyCode == '1') {
                this.bg.setAnimatedTile(this.animTile, 1);
                repaint();
            }
        }
    }
}
