// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.media;

/** Siemens MIDP 1.0 playback and timing subset. */
public interface Player extends Controllable {
    int CLOSED = 0;
    int UNREALIZED = 100;
    int REALIZED = 200;
    int PREFETCHED = 300;
    int STARTED = 400;
    long TIME_UNKNOWN = -1L;

    void realize() throws MediaException;
    void prefetch() throws MediaException;
    void start() throws MediaException;
    void stop() throws MediaException;
    void deallocate();
    void close();
    int getState();
    void setLoopCount(int count);
    String getContentType();
    long setMediaTime(long now) throws MediaException;
    long getMediaTime();
    long getDuration();
}
