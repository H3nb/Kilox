// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.PackageStreams;

public class ResourceStreamProof {
    private int first;
    private int second;
    private int end;

    public void scan(int handle) {
        first = PackageStreams.readByte(handle);
        second = PackageStreams.readByte(handle);
        end = PackageStreams.readByte(handle);
        PackageStreams.close(handle);
    }
}
