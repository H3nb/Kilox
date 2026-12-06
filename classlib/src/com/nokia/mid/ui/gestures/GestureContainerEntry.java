// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.gestures;

/**
 * Package-private container binding for registered {@link GestureInteractiveZone}s.
 */
final class GestureContainerEntry {
    final Object container;
    GestureListener listener;
    GestureInteractiveZone defaultZone;
    private GestureInteractiveZone[] zones = new GestureInteractiveZone[0];

    GestureContainerEntry(Object container) {
        this.container = container;
    }

    boolean addZone(GestureInteractiveZone zone, int maxZones) {
        if (zone == this.defaultZone) {
            return true;
        }
        for (int i = 0; i < this.zones.length; i++) {
            if (this.zones[i] == zone) {
                return true;
            }
        }
        if (this.zones.length >= maxZones) {
            return false;
        }
        GestureInteractiveZone[] next = new GestureInteractiveZone[this.zones.length + 1];
        for (int i = 0; i < this.zones.length; i++) {
            next[i] = this.zones[i];
        }
        next[this.zones.length] = zone;
        this.zones = next;
        return true;
    }

    void removeZone(GestureInteractiveZone zone) {
        if (zone == this.defaultZone || this.zones.length == 0) {
            return;
        }
        int found = -1;
        for (int i = 0; i < this.zones.length; i++) {
            if (this.zones[i] == zone) {
                found = i;
                break;
            }
        }
        if (found < 0) {
            return;
        }
        GestureInteractiveZone[] next = new GestureInteractiveZone[this.zones.length - 1];
        int dst = 0;
        for (int i = 0; i < this.zones.length; i++) {
            if (i != found) {
                next[dst++] = this.zones[i];
            }
        }
        this.zones = next;
    }

    void clearZones() {
        this.zones = new GestureInteractiveZone[0];
    }

    GestureInteractiveZone[] snapshotZones() {
        return this.zones;
    }
}
