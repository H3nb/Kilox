// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP declaration. Excluded from fixture JARs.
package javax.microedition.media;
public interface Player extends Controllable {
    int CLOSED = 0;
    int UNREALIZED = 100;
    int REALIZED = 200;
    int PREFETCHED = 300;
    int STARTED = 400;
    void realize() throws MediaException;
    void prefetch() throws MediaException;
    void start() throws MediaException;
    void stop() throws MediaException;
    void deallocate();
    void close();
    int getState();
    long setMediaTime(long micros) throws MediaException;
    long getMediaTime();
    long getDuration();
    String getContentType();
    void setLoopCount(int count);
    void addPlayerListener(PlayerListener listener);
    void removePlayerListener(PlayerListener listener);
}
