// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
public final class CompositionCanvas extends Canvas {
    private String title;
    private Image image;
    private int phase;
    private int keys;
    public CompositionCanvas() { super(); title = new String(new char[] {77, 69}).intern(); }
    protected void paint(Graphics graphics) {
        if (image == null) {
            byte[] encoded = new byte[] {-119,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,3,0,0,0,1,8,2,0,0,0,-108,-126,-125,-29,0,0,0,18,73,68,65,84,120,-100,99,96,96,96,16,50,9,-5,-1,-1,63,0,8,-52,3,-102,72,-61,15,12,0,0,0,0,73,69,78,68,-82,66,96,-126};
            phase = 1;
            image = Image.createImage(encoded, 0, encoded.length);
            phase = 2;
        }
        graphics.setColor(0x102030 + keys);
        graphics.fillRect(0, 0, getWidth(), getHeight());
        graphics.drawImage(image, 0, 0, 20);
        if (title == "ME" && title.charAt(1) == 69) { phase = 42 + keys; }
        else { phase = -1; }
    }
    protected void keyPressed(int code) { keys = keys + code; repaint(); }
}
