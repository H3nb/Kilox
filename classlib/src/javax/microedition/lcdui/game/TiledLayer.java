// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui.game;

import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

/**
 * Clean-room MIDP 2.0 TiledLayer implementation in Java with a single native
 * helper to update inherited Layer dimensions.
 */
public class TiledLayer extends Layer {
    private final int columns;
    private final int rows;
    private final int[] cells;
    private Image image;
    private int tileWidth;
    private int tileHeight;
    private int colsInImage;
    private int staticTileCount;
    private int[] animatedTiles;
    private int animatedCount;

    public TiledLayer(int columns, int rows, Image image, int tileWidth, int tileHeight) {
        super();
        if (image == null) {
            throw new NullPointerException();
        }
        if (columns < 1 || rows < 1 || tileWidth < 1 || tileHeight < 1) {
            throw new IllegalArgumentException();
        }
        int imgW = image.getWidth();
        int imgH = image.getHeight();
        if (imgW <= 0 || imgH <= 0 || (imgW % tileWidth) != 0 || (imgH % tileHeight) != 0) {
            throw new IllegalArgumentException();
        }

        this.columns = columns;
        this.rows = rows;
        this.cells = new int[columns * rows];
        this.animatedTiles = new int[4];
        this.animatedCount = 0;

        applyTileSet(image, tileWidth, tileHeight, false);
    }

    public int createAnimatedTile(int staticTileIndex) {
        if (staticTileIndex < 0 || staticTileIndex > this.staticTileCount) {
            throw new IndexOutOfBoundsException();
        }
        if (this.animatedCount == this.animatedTiles.length) {
            int[] grown = new int[this.animatedTiles.length * 2];
            for (int i = 0; i < this.animatedCount; i++) {
                grown[i] = this.animatedTiles[i];
            }
            this.animatedTiles = grown;
        }
        this.animatedTiles[this.animatedCount] = staticTileIndex;
        this.animatedCount++;
        return -this.animatedCount;
    }

    public void setAnimatedTile(int animatedTileIndex, int staticTileIndex) {
        int slot = animatedSlot(animatedTileIndex);
        if (staticTileIndex < 0 || staticTileIndex > this.staticTileCount) {
            throw new IndexOutOfBoundsException();
        }
        this.animatedTiles[slot] = staticTileIndex;
    }

    public int getAnimatedTile(int animatedTileIndex) {
        int slot = animatedSlot(animatedTileIndex);
        return this.animatedTiles[slot];
    }

    public void setCell(int col, int row, int tileIndex) {
        checkCellCoords(col, row);
        checkTileIndex(tileIndex);
        this.cells[row * this.columns + col] = tileIndex;
    }

    public int getCell(int col, int row) {
        checkCellCoords(col, row);
        return this.cells[row * this.columns + col];
    }

    public void fillCells(int col, int row, int numCols, int numRows, int tileIndex) {
        if (numCols < 0 || numRows < 0) {
            throw new IllegalArgumentException();
        }
        if (col < 0
                || row < 0
                || col > this.columns
                || row > this.rows
                || numCols > this.columns - col
                || numRows > this.rows - row) {
            throw new IndexOutOfBoundsException();
        }
        checkTileIndex(tileIndex);
        for (int r = row; r < row + numRows; r++) {
            int rowBase = r * this.columns;
            for (int c = col; c < col + numCols; c++) {
                this.cells[rowBase + c] = tileIndex;
            }
        }
    }

    public final int getCellWidth() {
        return this.tileWidth;
    }

    public final int getCellHeight() {
        return this.tileHeight;
    }

    public final int getColumns() {
        return this.columns;
    }

    public final int getRows() {
        return this.rows;
    }

    public void setStaticTileSet(Image image, int tileWidth, int tileHeight) {
        if (image == null) {
            throw new NullPointerException();
        }
        if (tileWidth < 1 || tileHeight < 1) {
            throw new IllegalArgumentException();
        }
        int imgW = image.getWidth();
        int imgH = image.getHeight();
        if (imgW <= 0 || imgH <= 0 || (imgW % tileWidth) != 0 || (imgH % tileHeight) != 0) {
            throw new IllegalArgumentException();
        }
        applyTileSet(image, tileWidth, tileHeight, true);
    }

    public final void paint(Graphics g) {
        if (g == null) {
            throw new NullPointerException();
        }
        if (!isVisible()) {
            return;
        }
        int clipW = g.getClipWidth();
        int clipH = g.getClipHeight();
        if (clipW <= 0 || clipH <= 0) {
            return;
        }

        int layerX = getX();
        int layerY = getY();
        int clipLeft = g.getClipX();
        int clipTop = g.getClipY();
        int clipRight = clipLeft + clipW;
        int clipBottom = clipTop + clipH;

        int startCol = floorDiv(clipLeft - layerX, this.tileWidth);
        int endCol = floorDiv(clipRight - 1 - layerX, this.tileWidth);
        int startRow = floorDiv(clipTop - layerY, this.tileHeight);
        int endRow = floorDiv(clipBottom - 1 - layerY, this.tileHeight);

        if (startCol < 0) {
            startCol = 0;
        }
        if (startRow < 0) {
            startRow = 0;
        }
        if (endCol >= this.columns) {
            endCol = this.columns - 1;
        }
        if (endRow >= this.rows) {
            endRow = this.rows - 1;
        }
        if (startCol > endCol || startRow > endRow) {
            return;
        }

        int anchor = Graphics.TOP | Graphics.LEFT;
        for (int row = startRow; row <= endRow; row++) {
            int rowBase = row * this.columns;
            int destY = layerY + row * this.tileHeight;
            for (int col = startCol; col <= endCol; col++) {
                int tile = this.cells[rowBase + col];
                if (tile < 0) {
                    tile = this.animatedTiles[-tile - 1];
                }
                if (tile <= 0) {
                    continue;
                }
                int zeroBased = tile - 1;
                int srcX = (zeroBased % this.colsInImage) * this.tileWidth;
                int srcY = (zeroBased / this.colsInImage) * this.tileHeight;
                int destX = layerX + col * this.tileWidth;
                g.drawRegion(
                        this.image,
                        srcX,
                        srcY,
                        this.tileWidth,
                        this.tileHeight,
                        0,
                        destX,
                        destY,
                        anchor);
            }
        }
    }

    private void applyTileSet(Image image, int tileWidth, int tileHeight, boolean resetIfShrunk) {
        int cols = image.getWidth() / tileWidth;
        int rowsInImg = image.getHeight() / tileHeight;
        int newStaticCount = cols * rowsInImg;
        boolean clearCells = resetIfShrunk && newStaticCount < this.staticTileCount;

        this.image = image;
        this.tileWidth = tileWidth;
        this.tileHeight = tileHeight;
        this.colsInImage = cols;
        this.staticTileCount = newStaticCount;

        if (clearCells) {
            for (int i = 0; i < this.cells.length; i++) {
                this.cells[i] = 0;
            }
            this.animatedCount = 0;
        }

        setWidthImpl(this.columns * tileWidth);
        setHeightImpl(this.rows * tileHeight);
    }

    int resolvedTile(int col, int row) {
        int tile = this.cells[row * this.columns + col];
        if (tile < 0) {
            tile = this.animatedTiles[-tile - 1];
        }
        return tile;
    }

    Image tileImage() {
        return this.image;
    }

    int tileColsInImage() {
        return this.colsInImage;
    }

    private int animatedSlot(int animatedTileIndex) {
        if (animatedTileIndex >= 0 || -animatedTileIndex > this.animatedCount) {
            throw new IndexOutOfBoundsException();
        }
        return -animatedTileIndex - 1;
    }

    private void checkCellCoords(int col, int row) {
        if (col < 0 || col >= this.columns || row < 0 || row >= this.rows) {
            throw new IndexOutOfBoundsException();
        }
    }

    private void checkTileIndex(int tileIndex) {
        if (tileIndex > this.staticTileCount || tileIndex < -this.animatedCount) {
            throw new IndexOutOfBoundsException();
        }
    }

    private static int floorDiv(int a, int b) {
        int q = a / b;
        int r = a % b;
        if (r != 0 && a < 0) {
            q--;
        }
        return q;
    }
}
