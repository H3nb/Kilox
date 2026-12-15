// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.gestures;

/**
 * Package-private container binding for registered {@link GestureInteractiveZone}s.
 */
final class GestureContainerEntry {
    final Object container;
    GestureListener listener;
    GestureInteractiveZone defaultZone;
    boolean defaultZoneActive;
    private boolean defaultZoneExplicit;
    private GestureInteractiveZone[] zones = new GestureInteractiveZone[0];

    GestureContainerEntry(Object container) {
        this.container = container;
    }

    boolean addZone(GestureInteractiveZone zone, int maxZones) {
        if (zone == this.defaultZone) {
            this.defaultZoneActive = true;
            this.defaultZoneExplicit = true;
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
        if (zone == this.defaultZone) {
            this.defaultZoneActive = false;
            this.defaultZoneExplicit = false;
            return;
        }
        if (this.zones.length == 0) {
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
        this.defaultZoneActive = false;
        this.defaultZoneExplicit = false;
    }

    GestureInteractiveZone[] snapshotZones() {
        if (this.zones.length == 0) {
            if (this.defaultZone != null && this.defaultZoneActive) {
                return new GestureInteractiveZone[] { this.defaultZone };
            }
            return this.zones;
        }
        if (this.defaultZone != null && this.defaultZoneExplicit) {
            GestureInteractiveZone[] combined = new GestureInteractiveZone[this.zones.length + 1];
            combined[0] = this.defaultZone;
            for (int i = 0; i < this.zones.length; i++) {
                combined[i + 1] = this.zones[i];
            }
            return combined;
        }
        return this.zones;
    }
}
