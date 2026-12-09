// SPDX-License-Identifier: GPL-3.0-only
package com.samsung.util;

public class SM {
    private String destAddress;
    private String callbackAddress;
    private String data;

    public SM() {}

    public SM(String dest, String callback, String textData) {
        this.destAddress = dest;
        this.callbackAddress = callback;
        this.data = textData;
    }

    public String getData() {
        return data;
    }

    public void setData(String textData) {
        this.data = textData;
    }

    public String getDestAddress() {
        return destAddress;
    }

    public void setDestAddress(String address) {
        this.destAddress = address;
    }

    public String getCallbackAddress() {
        return callbackAddress;
    }

    public void setCallbackAddress(String address) {
        this.callbackAddress = address;
    }
}
