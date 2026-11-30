// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.sensor;

/** Clean-room JSR-256 SensorInfo interface. */
public interface SensorInfo {
    int CONN_EMBEDDED = 1;
    int CONN_REMOTE = 2;
    int CONN_SHORT_RANGE_WIRELESS = 4;
    int CONN_WIRED = 8;
    String CONTEXT_TYPE_AMBIENT = "ambient";
    String CONTEXT_TYPE_DEVICE = "device";
    String CONTEXT_TYPE_USER = "user";
    String PROP_LATITUDE = "latitude";
    String PROP_LOCATION = "location";
    String PROP_LONGITUDE = "longitude";
    String PROP_MAX_RATE = "maxSamplingRate";
    String PROP_VENDOR = "vendor";

    ChannelInfo[] getChannelInfos();
    int getConnectionType();
    String getContextType();
    String getDescription();
    int getMaxBufferSize();
    String getModel();
    Object getProperty(String name);
    String[] getPropertyNames();
    String getQuantity();
    String getUrl();
    boolean isAvailabilityPushSupported();
    boolean isAvailable();
    boolean isConditionPushSupported();
}
