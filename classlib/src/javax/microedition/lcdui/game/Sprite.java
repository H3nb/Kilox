// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui.game;

import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

/**
 * Clean-room MIDP 2.0 {@code javax.microedition.lcdui.game.Sprite}.
 */
public class Sprite extends Layer {
    public static final int TRANS_NONE = 0;
    public static final int TRANS_MIRROR_ROT180 = 1;
    public static final int TRANS_MIRROR = 2;
    public static final int TRANS_ROT180 = 3;
    public static final int TRANS_MIRROR_ROT270 = 4;
    public static final int TRANS_ROT90 = 5;
    public static final int TRANS_ROT270 = 6;
    public static final int TRANS_MIRROR_ROT90 = 7;

    private Image image;
    private int frameWidth;
    private int frameHeight;
    private int colsInImage;
    private int rawFrameCount;
    private int[] sequence;
    private int frame;
    private int refX;
    private int refY;
    private int transform;
    private int colX;
    private int colY;
    private int colWidth;
    private int colHeight;
    private int[] pixelScratch;

    public Sprite(Image image) {
        this(image, requireImage(image).getWidth(), image.getHeight());
    }

    public Sprite(Image image, int frameWidth, int frameHeight) {
        super();
        initFromImage(image, frameWidth, frameHeight, true);
    }

    public Sprite(Sprite s) {
        super();
        if (s == null) {
            throw new NullPointerException();
        }
        this.image = s.image.isMutable() ? Image.createImage(s.image) : s.image;
        this.frameWidth = s.frameWidth;
        this.frameHeight = s.frameHeight;
        this.colsInImage = s.colsInImage;
        this.rawFrameCount = s.rawFrameCount;
        if (s.sequence != null) {
            this.sequence = new int[s.sequence.length];
            System.arraycopy(s.sequence, 0, this.sequence, 0, s.sequence.length);
        }
        this.frame = s.frame;
        this.refX = s.refX;
        this.refY = s.refY;
        this.transform = s.transform;
        this.colX = s.colX;
        this.colY = s.colY;
        this.colWidth = s.colWidth;
        this.colHeight = s.colHeight;
        this.x = s.x;
        this.y = s.y;
        this.width = s.width;
        this.height = s.height;
        this.visible = s.visible;
    }

    private static Image requireImage(Image image) {
        if (image == null) {
            throw new NullPointerException();
        }
        return image;
    }

    private void initFromImage(Image img, int fw, int fh, boolean initial) {
        if (img == null) {
            throw new NullPointerException();
        }
        if (fw < 1 || fh < 1) {
            throw new IllegalArgumentException();
        }
        int imgW = img.getWidth();
        int imgH = img.getHeight();
        if (imgW <= 0 || imgH <= 0 || (imgW % fw) != 0 || (imgH % fh) != 0) {
            throw new IllegalArgumentException();
        }
        int cols = imgW / fw;
        int rows = imgH / fh;
        int count = cols * rows;
        boolean dimsChanged = initial || fw != this.frameWidth || fh != this.frameHeight;

        int oldRefX = initial ? 0 : getRefPixelX();
        int oldRefY = initial ? 0 : getRefPixelY();

        this.image = img;
        this.frameWidth = fw;
        this.frameHeight = fh;
        this.colsInImage = cols;
        if (initial || count < this.rawFrameCount) {
            this.sequence = null;
            this.frame = 0;
        }
        this.rawFrameCount = count;
        if (dimsChanged) {
            this.colX = 0;
            this.colY = 0;
            this.colWidth = fw;
            this.colHeight = fh;
        }
        updateDimensions();
        if (!initial) {
            this.x = oldRefX - transformedX(this.refX, this.refY);
            this.y = oldRefY - transformedY(this.refX, this.refY);
        }
    }

    private void updateDimensions() {
        if (swapsAxes(this.transform)) {
            this.width = this.frameHeight;
            this.height = this.frameWidth;
        } else {
            this.width = this.frameWidth;
            this.height = this.frameHeight;
        }
    }

    private static boolean swapsAxes(int t) {
        return t == TRANS_MIRROR_ROT270
                || t == TRANS_ROT90
                || t == TRANS_ROT270
                || t == TRANS_MIRROR_ROT90;
    }

    private int transformedX(int sx, int sy) {
        switch (this.transform) {
            case TRANS_NONE:
            case TRANS_MIRROR_ROT180:
                return sx;
            case TRANS_MIRROR:
            case TRANS_ROT180:
                return this.frameWidth - 1 - sx;
            case TRANS_MIRROR_ROT270:
            case TRANS_ROT270:
                return sy;
            case TRANS_ROT90:
            case TRANS_MIRROR_ROT90:
                return this.frameHeight - 1 - sy;
            default:
                return sx;
        }
    }

    private int transformedY(int sx, int sy) {
        switch (this.transform) {
            case TRANS_NONE:
            case TRANS_MIRROR:
                return sy;
            case TRANS_MIRROR_ROT180:
            case TRANS_ROT180:
                return this.frameHeight - 1 - sy;
            case TRANS_MIRROR_ROT270:
            case TRANS_ROT90:
                return sx;
            case TRANS_ROT270:
            case TRANS_MIRROR_ROT90:
                return this.frameWidth - 1 - sx;
            default:
                return sy;
        }
    }

    private int rawX(int tx, int ty) {
        switch (this.transform) {
            case TRANS_NONE:
            case TRANS_MIRROR_ROT180:
                return tx;
            case TRANS_MIRROR:
            case TRANS_ROT180:
                return this.frameWidth - 1 - tx;
            case TRANS_MIRROR_ROT270:
            case TRANS_ROT90:
                return ty;
            case TRANS_ROT270:
            case TRANS_MIRROR_ROT90:
                return this.frameWidth - 1 - ty;
            default:
                return tx;
        }
    }

    private int rawY(int tx, int ty) {
        switch (this.transform) {
            case TRANS_NONE:
            case TRANS_MIRROR:
                return ty;
            case TRANS_MIRROR_ROT180:
            case TRANS_ROT180:
                return this.frameHeight - 1 - ty;
            case TRANS_MIRROR_ROT270:
            case TRANS_ROT270:
                return tx;
            case TRANS_ROT90:
            case TRANS_MIRROR_ROT90:
                return this.frameHeight - 1 - tx;
            default:
                return ty;
        }
    }

    public void defineReferencePixel(int x, int y) {
        this.refX = x;
        this.refY = y;
    }

    public void setRefPixelPosition(int x, int y) {
        this.x = x - transformedX(this.refX, this.refY);
        this.y = y - transformedY(this.refX, this.refY);
    }

    public int getRefPixelX() {
        return this.x + transformedX(this.refX, this.refY);
    }

    public int getRefPixelY() {
        return this.y + transformedY(this.refX, this.refY);
    }

    public void setFrame(int sequenceIndex) {
        int len = getFrameSequenceLength();
        if (sequenceIndex < 0 || sequenceIndex >= len) {
            throw new IndexOutOfBoundsException();
        }
        this.frame = sequenceIndex;
    }

    public final int getFrame() {
        return this.frame;
    }

    public int getRawFrameCount() {
        return this.rawFrameCount;
    }

    public int getFrameSequenceLength() {
        return this.sequence == null ? this.rawFrameCount : this.sequence.length;
    }

    public void nextFrame() {
        this.frame = (this.frame + 1) % getFrameSequenceLength();
    }

    public void prevFrame() {
        int len = getFrameSequenceLength();
        this.frame = (this.frame == 0) ? (len - 1) : (this.frame - 1);
    }

    public final void paint(Graphics g) {
        if (g == null) {
            throw new NullPointerException();
        }
        if (!this.visible) {
            return;
        }
        int rawIndex = currentRawFrame();
        int srcX = (rawIndex % this.colsInImage) * this.frameWidth;
        int srcY = (rawIndex / this.colsInImage) * this.frameHeight;
        g.drawRegion(
                this.image,
                srcX,
                srcY,
                this.frameWidth,
                this.frameHeight,
                this.transform,
                this.x,
                this.y,
                Graphics.TOP | Graphics.LEFT);
    }

    public void setFrameSequence(int[] sequence) {
        if (sequence == null) {
            this.sequence = null;
            this.frame = 0;
            return;
        }
        if (sequence.length < 1) {
            throw new IllegalArgumentException();
        }
        int[] copy = new int[sequence.length];
        for (int i = 0; i < sequence.length; i++) {
            int idx = sequence[i];
            if (idx < 0 || idx >= this.rawFrameCount) {
                throw new ArrayIndexOutOfBoundsException();
            }
            copy[i] = idx;
        }
        this.sequence = copy;
        this.frame = 0;
    }

    public void setImage(Image img, int frameWidth, int frameHeight) {
        initFromImage(img, frameWidth, frameHeight, false);
    }

    public void defineCollisionRectangle(int x, int y, int width, int height) {
        if (width < 0 || height < 0) {
            throw new IllegalArgumentException();
        }
        this.colX = x;
        this.colY = y;
        this.colWidth = width;
        this.colHeight = height;
    }

    public void setTransform(int transform) {
        if (transform < TRANS_NONE || transform > TRANS_MIRROR_ROT90) {
            throw new IllegalArgumentException();
        }
        int oldRefX = getRefPixelX();
        int oldRefY = getRefPixelY();
        this.transform = transform;
        updateDimensions();
        this.x = oldRefX - transformedX(this.refX, this.refY);
        this.y = oldRefY - transformedY(this.refX, this.refY);
    }

    private int currentRawFrame() {
        return this.sequence == null ? this.frame : this.sequence[this.frame];
    }

    private int colLeft() {
        int x0 = transformedX(this.colX, this.colY);
        int x1 = transformedX(this.colX + this.colWidth - 1, this.colY + this.colHeight - 1);
        return this.x + (x0 < x1 ? x0 : x1);
    }

    private int colRight() {
        int x0 = transformedX(this.colX, this.colY);
        int x1 = transformedX(this.colX + this.colWidth - 1, this.colY + this.colHeight - 1);
        return this.x + (x0 > x1 ? x0 : x1) + 1;
    }

    private int colTop() {
        int y0 = transformedY(this.colX, this.colY);
        int y1 = transformedY(this.colX + this.colWidth - 1, this.colY + this.colHeight - 1);
        return this.y + (y0 < y1 ? y0 : y1);
    }

    private int colBottom() {
        int y0 = transformedY(this.colX, this.colY);
        int y1 = transformedY(this.colX + this.colWidth - 1, this.colY + this.colHeight - 1);
        return this.y + (y0 > y1 ? y0 : y1) + 1;
    }

    private boolean isOpaqueAtWorld(int wx, int wy, int[] framePixels) {
        int tx = wx - this.x;
        int ty = wy - this.y;
        int sx = rawX(tx, ty);
        int sy = rawY(tx, ty);
        if (sx < 0 || sx >= this.frameWidth || sy < 0 || sy >= this.frameHeight) {
            return false;
        }
        return (framePixels[sy * this.frameWidth + sx] & 0xFF000000) == 0xFF000000;
    }

    private int[] readCurrentFramePixels() {
        int rawIndex = currentRawFrame();
        int srcX = (rawIndex % this.colsInImage) * this.frameWidth;
        int srcY = (rawIndex / this.colsInImage) * this.frameHeight;
        int needed = this.frameWidth * this.frameHeight;
        int[] buf = this.pixelScratch;
        if (buf == null || buf.length < needed) {
            buf = new int[needed];
            this.pixelScratch = buf;
        }
        this.image.getRGB(buf, 0, this.frameWidth, srcX, srcY, this.frameWidth, this.frameHeight);
        return buf;
    }

    public final boolean collidesWith(Sprite s, boolean pixelLevel) {
        if (s == null) {
            throw new NullPointerException();
        }
        if (!this.visible || !s.visible) {
            return false;
        }
        if (this.colWidth <= 0 || this.colHeight <= 0 || s.colWidth <= 0 || s.colHeight <= 0) {
            return false;
        }
        int a0, a1, a2, a3;
        {
            int cx0 = this.colX;
            int cy0 = this.colY;
            int cx1 = cx0 + this.colWidth - 1;
            int cy1 = cy0 + this.colHeight - 1;
            int x0, y0, x1, y1;
            int t = this.transform;
            if (t == 0) {
                x0 = cx0; y0 = cy0; x1 = cx1; y1 = cy1;
            } else if (t == 1) {
                x0 = cx0; y0 = this.frameHeight - 1 - cy0;
                x1 = cx1; y1 = this.frameHeight - 1 - cy1;
            } else if (t == 2) {
                x0 = this.frameWidth - 1 - cx0; y0 = cy0;
                x1 = this.frameWidth - 1 - cx1; y1 = cy1;
            } else if (t == 3) {
                x0 = this.frameWidth - 1 - cx0; y0 = this.frameHeight - 1 - cy0;
                x1 = this.frameWidth - 1 - cx1; y1 = this.frameHeight - 1 - cy1;
            } else if (t == 4) {
                x0 = cy0; y0 = cx0; x1 = cy1; y1 = cx1;
            } else if (t == 5) {
                x0 = this.frameHeight - 1 - cy0; y0 = cx0;
                x1 = this.frameHeight - 1 - cy1; y1 = cx1;
            } else if (t == 6) {
                x0 = cy0; y0 = this.frameWidth - 1 - cx0;
                x1 = cy1; y1 = this.frameWidth - 1 - cx1;
            } else {
                x0 = this.frameHeight - 1 - cy0; y0 = this.frameWidth - 1 - cx0;
                x1 = this.frameHeight - 1 - cy1; y1 = this.frameWidth - 1 - cx1;
            }
            a0 = this.x + (x0 < x1 ? x0 : x1);
            a2 = this.x + (x0 > x1 ? x0 : x1) + 1;
            a1 = this.y + (y0 < y1 ? y0 : y1);
            a3 = this.y + (y0 > y1 ? y0 : y1) + 1;
        }
        int b0, b1, b2, b3;
        {
            int cx0 = s.colX;
            int cy0 = s.colY;
            int cx1 = cx0 + s.colWidth - 1;
            int cy1 = cy0 + s.colHeight - 1;
            int x0, y0, x1, y1;
            int t = s.transform;
            if (t == 0) {
                x0 = cx0; y0 = cy0; x1 = cx1; y1 = cy1;
            } else if (t == 1) {
                x0 = cx0; y0 = s.frameHeight - 1 - cy0;
                x1 = cx1; y1 = s.frameHeight - 1 - cy1;
            } else if (t == 2) {
                x0 = s.frameWidth - 1 - cx0; y0 = cy0;
                x1 = s.frameWidth - 1 - cx1; y1 = cy1;
            } else if (t == 3) {
                x0 = s.frameWidth - 1 - cx0; y0 = s.frameHeight - 1 - cy0;
                x1 = s.frameWidth - 1 - cx1; y1 = s.frameHeight - 1 - cy1;
            } else if (t == 4) {
                x0 = cy0; y0 = cx0; x1 = cy1; y1 = cx1;
            } else if (t == 5) {
                x0 = s.frameHeight - 1 - cy0; y0 = cx0;
                x1 = s.frameHeight - 1 - cy1; y1 = cx1;
            } else if (t == 6) {
                x0 = cy0; y0 = s.frameWidth - 1 - cx0;
                x1 = cy1; y1 = s.frameWidth - 1 - cx1;
            } else {
                x0 = s.frameHeight - 1 - cy0; y0 = s.frameWidth - 1 - cx0;
                x1 = s.frameHeight - 1 - cy1; y1 = s.frameWidth - 1 - cx1;
            }
            b0 = s.x + (x0 < x1 ? x0 : x1);
            b2 = s.x + (x0 > x1 ? x0 : x1) + 1;
            b1 = s.y + (y0 < y1 ? y0 : y1);
            b3 = s.y + (y0 > y1 ? y0 : y1) + 1;
        }
        int left = a0 > b0 ? a0 : b0;
        int top = a1 > b1 ? a1 : b1;
        int right = a2 < b2 ? a2 : b2;
        int bottom = a3 < b3 ? a3 : b3;
        if (left >= right || top >= bottom) {
            return false;
        }
        if (!pixelLevel) {
            return true;
        }
        int[] pixelsA = this.readCurrentFramePixels();
        int[] pixelsB = (s == this) ? pixelsA : s.readCurrentFramePixels();
        int ax = this.x, ay = this.y, afw = this.frameWidth, afh = this.frameHeight, at = this.transform;
        int bx = s.x, by = s.y, bfw = s.frameWidth, bfh = s.frameHeight, bt = s.transform;
        for (int wy = top; wy < bottom; wy++) {
            int tya = wy - ay;
            int tyb = wy - by;
            for (int wx = left; wx < right; wx++) {
                int txa = wx - ax;
                int sxa, sya;
                if (at == 0) { sxa = txa; sya = tya; }
                else if (at == 1) { sxa = txa; sya = afh - 1 - tya; }
                else if (at == 2) { sxa = afw - 1 - txa; sya = tya; }
                else if (at == 3) { sxa = afw - 1 - txa; sya = afh - 1 - tya; }
                else if (at == 4) { sxa = tya; sya = txa; }
                else if (at == 5) { sxa = tya; sya = afh - 1 - txa; }
                else if (at == 6) { sxa = afw - 1 - tya; sya = txa; }
                else { sxa = afw - 1 - tya; sya = afh - 1 - txa; }
                if (sxa < 0 || sxa >= afw || sya < 0 || sya >= afh) {
                    continue;
                }
                if ((pixelsA[sya * afw + sxa] & 0xFF000000) != 0xFF000000) {
                    continue;
                }
                int txb = wx - bx;
                int sxb, syb;
                if (bt == 0) { sxb = txb; syb = tyb; }
                else if (bt == 1) { sxb = txb; syb = bfh - 1 - tyb; }
                else if (bt == 2) { sxb = bfw - 1 - txb; syb = tyb; }
                else if (bt == 3) { sxb = bfw - 1 - txb; syb = bfh - 1 - tyb; }
                else if (bt == 4) { sxb = tyb; syb = txb; }
                else if (bt == 5) { sxb = tyb; syb = bfh - 1 - txb; }
                else if (bt == 6) { sxb = bfw - 1 - tyb; syb = txb; }
                else { sxb = bfw - 1 - tyb; syb = bfh - 1 - txb; }
                if (sxb >= 0 && sxb < bfw && syb >= 0 && syb < bfh
                        && (pixelsB[syb * bfw + sxb] & 0xFF000000) == 0xFF000000) {
                    return true;
                }
            }
        }
        return false;
    }

    public final boolean collidesWith(Image image, int x, int y, boolean pixelLevel) {
        if (image == null) {
            throw new NullPointerException();
        }
        if (!this.visible || this.colWidth <= 0 || this.colHeight <= 0) {
            return false;
        }
        int imgW = image.getWidth();
        int imgH = image.getHeight();
        if (imgW <= 0 || imgH <= 0) {
            return false;
        }
        int a0 = this.colLeft();
        int a1 = this.colTop();
        int a2 = this.colRight();
        int a3 = this.colBottom();
        int left = a0 > x ? a0 : x;
        int top = a1 > y ? a1 : y;
        int right = a2 < (x + imgW) ? a2 : (x + imgW);
        int bottom = a3 < (y + imgH) ? a3 : (y + imgH);
        if (left >= right || top >= bottom) {
            return false;
        }
        if (!pixelLevel) {
            return true;
        }
        int[] pixelsA = this.readCurrentFramePixels();
        int overlapW = right - left;
        int overlapH = bottom - top;
        int[] pixelsB = new int[overlapW * overlapH];
        image.getRGB(pixelsB, 0, overlapW, left - x, top - y, overlapW, overlapH);
        for (int row = 0; row < overlapH; row++) {
            int wy = top + row;
            int rowOff = row * overlapW;
            for (int col = 0; col < overlapW; col++) {
                if ((pixelsB[rowOff + col] & 0xFF000000) == 0xFF000000
                        && this.isOpaqueAtWorld(left + col, wy, pixelsA)) {
                    return true;
                }
            }
        }
        return false;
    }

    public final boolean collidesWith(TiledLayer t, boolean pixelLevel) {
        if (t == null) {
            throw new NullPointerException();
        }
        if (!this.visible || !t.isVisible() || this.colWidth <= 0 || this.colHeight <= 0) {
            return false;
        }
        int a0 = this.colLeft();
        int a1 = this.colTop();
        int a2 = this.colRight();
        int a3 = this.colBottom();
        int tx = t.getX();
        int ty = t.getY();
        int left = a0 > tx ? a0 : tx;
        int top = a1 > ty ? a1 : ty;
        int right = a2 < (tx + t.getWidth()) ? a2 : (tx + t.getWidth());
        int bottom = a3 < (ty + t.getHeight()) ? a3 : (ty + t.getHeight());
        if (left >= right || top >= bottom) {
            return false;
        }
        int cellW = t.getCellWidth();
        int cellH = t.getCellHeight();
        int startCol = (left - tx) / cellW;
        int endCol = (right - 1 - tx) / cellW;
        int startRow = (top - ty) / cellH;
        int endRow = (bottom - 1 - ty) / cellH;
        int[] pixelsA = pixelLevel ? this.readCurrentFramePixels() : null;
        int[] tileBuf = pixelLevel ? new int[cellW * cellH] : null;
        Image tileImg = pixelLevel ? t.tileImage() : null;
        int tileCols = pixelLevel ? t.tileColsInImage() : 1;

        for (int row = startRow; row <= endRow; row++) {
            for (int col = startCol; col <= endCol; col++) {
                int tile = t.resolvedTile(col, row);
                if (tile <= 0) {
                    continue;
                }
                if (!pixelLevel) {
                    return true;
                }
                int zero = tile - 1;
                int srcX = (zero % tileCols) * cellW;
                int srcY = (zero / tileCols) * cellH;
                tileImg.getRGB(tileBuf, 0, cellW, srcX, srcY, cellW, cellH);
                int cellLeft = tx + col * cellW;
                int cellTop = ty + row * cellH;
                int oLeft = left > cellLeft ? left : cellLeft;
                int oTop = top > cellTop ? top : cellTop;
                int oRight = right < (cellLeft + cellW) ? right : (cellLeft + cellW);
                int oBottom = bottom < (cellTop + cellH) ? bottom : (cellTop + cellH);
                for (int wy = oTop; wy < oBottom; wy++) {
                    int tyLocal = wy - cellTop;
                    int rowOff = tyLocal * cellW;
                    for (int wx = oLeft; wx < oRight; wx++) {
                        int txLocal = wx - cellLeft;
                        if ((tileBuf[rowOff + txLocal] & 0xFF000000) == 0xFF000000
                                && this.isOpaqueAtWorld(wx, wy, pixelsA)) {
                            return true;
                        }
                    }
                }
            }
        }
        return false;
    }
}
