// SPDX-License-Identifier: MIT
using System;
using System.IO;
using System.Runtime.InteropServices;

static class KiloxHost
{
    const string Lib = "kilox_cabi";
    const CallingConvention C = CallingConvention.Cdecl;
    const uint Abi = 0x00010000;
    const uint Pause = 1, Resume = 2, MidletPause = 3, Start = 4, Destroy = 6;
    const uint Press = 1, KeyUp = 2, TouchUp = 3;

    [StructLayout(LayoutKind.Sequential)]
    struct Config {
        public uint size, width, height, number, rate, flags;
        public long epoch;
        public IntPtr locale;
        public UIntPtr localeLength;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Step {
        public uint size, state, execution, flags, width, height;
        public ulong generation;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Frame {
        public uint size, width, height, stride;
        public ulong generation;
        public IntPtr pixels;
        public UIntPtr count;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Screen {
        public uint size, kind;
        public UIntPtr commands, fields;
        public IntPtr title;
        public UIntPtr titleLength;
    }
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_ui(
        IntPtr e, ref IntPtr view, ref Screen screen);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_ui_destroy(ref IntPtr view);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_abi_version();
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_create(
        uint abi, ref Config config, byte[] jar, UIntPtr length, IntPtr jad, UIntPtr jadLength,
        ref IntPtr engine, IntPtr error);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_info(
        IntPtr e, out uint rate, out uint features, [Out] byte[] digest, UIntPtr capacity);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_advance(
        IntPtr e, ulong ns, ref Step step, IntPtr error);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_control(
        IntPtr e, uint action, IntPtr error);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_key(IntPtr e, int key, uint action);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_pointer(
        IntPtr e, int id, int x, int y, uint action);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_frame(IntPtr e, ref Frame frame);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_take_audio(IntPtr e, ref IntPtr audio);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_audio_pull(
        IntPtr audio, [Out] short[] samples, UIntPtr frames);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_audio_destroy(ref IntPtr audio);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_export_rms(
        IntPtr e, ref IntPtr blob, IntPtr error);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_import_rms(
        IntPtr e, byte[] bytes, UIntPtr length, IntPtr error);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_blob_view(
        IntPtr blob, out IntPtr bytes, out UIntPtr length);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_blob_destroy(ref IntPtr blob);
    [DllImport(Lib, CallingConvention=C)] static extern uint kilox_engine_destroy(ref IntPtr e);

    static void Check(bool condition, string reason)
    {
        if (!condition) throw new InvalidOperationException(reason);
    }

    static void Ok(uint status) { Check(status == 0, "Kilox status " + status); }

    static Step Tick(IntPtr e)
    {
        var step = new Step { size = (uint)Marshal.SizeOf(typeof(Step)) };
        Ok(kilox_engine_advance(e, 16666667, ref step, IntPtr.Zero));
        return step;
    }

    static void Pixel(IntPtr e, int x, int y, uint expected)
    {
        var f = new Frame { size = (uint)Marshal.SizeOf(typeof(Frame)) };
        Ok(kilox_engine_frame(e, ref f));
        Check(f.width == 240 && f.height == 320 && f.stride == 240 &&
              f.count.ToUInt64() == 76800 && f.pixels != IntPtr.Zero, "Invalid surface");
        // End the pixel borrow before calling the engine again.
        uint pixel = unchecked((uint)Marshal.ReadInt32(f.pixels, 4 * (y * 240 + x)));
        Check(pixel == expected, "Unexpected pixel " + pixel.ToString("x8"));
    }

    static void Audio(IntPtr e)
    {
        IntPtr audio = IntPtr.Zero;
        Ok(kilox_engine_take_audio(e, ref audio));
        try {
            var pcm = new short[2048];
            Ok(kilox_audio_pull(audio, pcm, (UIntPtr)(pcm.Length / 2)));
            Check(Array.Exists(pcm, sample => sample != 0), "Silent tone");
        } finally {
            Ok(kilox_audio_destroy(ref audio));
        }
        Check(audio == IntPtr.Zero, "Audio slot still live");
    }

    static void Export(IntPtr e)
    {
        IntPtr blob = IntPtr.Zero;
        Ok(kilox_engine_export_rms(e, ref blob, IntPtr.Zero));
        try {
            IntPtr data;
            UIntPtr length;
            Ok(kilox_blob_view(blob, out data, out length));
            var bytes = new byte[checked((int)length.ToUInt64())];
            Marshal.Copy(data, bytes, 0, bytes.Length);
            File.WriteAllBytes("records.rms", bytes);
        } finally {
            Ok(kilox_blob_destroy(ref blob));
        }
    }

    static void Main(string[] args)
    {
        uint features = uint.Parse(args[0]), launch = uint.Parse(args[1]);
        Check(kilox_abi_version() >> 16 == Abi >> 16, "ABI mismatch");
        var jar = File.ReadAllBytes("fixture.jar");
        var cfg = new Config { size = (uint)Marshal.SizeOf(typeof(Config)), width = 240, height = 320, number = 1 };
        IntPtr e = IntPtr.Zero;
        uint required = launch > 1 && kilox_abi_version() >= Abi + 1 ? Abi + 1 : Abi;
        Ok(kilox_engine_create(required, ref cfg, jar, (UIntPtr)jar.Length, IntPtr.Zero, UIntPtr.Zero, ref e, IntPtr.Zero));
        try {
            uint rate, actual;
            Ok(kilox_engine_info(e, out rate, out actual, new byte[32], (UIntPtr)32));
            Check(actual == features && rate == 44100, "Unexpected build");
            if (launch > 1) {
                var bytes = File.ReadAllBytes("records.rms");
                Ok(kilox_engine_import_rms(e, bytes, (UIntPtr)bytes.Length, IntPtr.Zero));
                Check(kilox_engine_import_rms(e, bytes, (UIntPtr)(bytes.Length - 1), IntPtr.Zero) != 0,
                      "Truncated RMS accepted");
            }
            var first = Tick(e);
            Check(first.state == 2 && (first.flags & 1) == 0, "Fixture startup");
            if (required > Abi) {
                var screen = new Screen { size = (uint)Marshal.SizeOf(typeof(Screen)) };
                IntPtr view = IntPtr.Zero;
                Ok(kilox_engine_ui(e, ref view, ref screen));
                try { Check(screen.kind == 1, "Expected Canvas"); }
                finally { Ok(kilox_ui_destroy(ref view)); }
            }
            Pixel(e, 130, 20, 0xff902000 | launch);
            Pixel(e, 20, 100, 0xff193049);
            Audio(e);
            Ok(kilox_engine_key(e, 53, Press));
            Ok(kilox_engine_key(e, 53, KeyUp));
            Ok(kilox_engine_pointer(e, 0, 120, 160, Press));
            Ok(kilox_engine_pointer(e, 0, 120, 160, TouchUp));
            Tick(e);
            Pixel(e, 20, 100, 0xffeabe33);
            Pixel(e, 130, 100, 0xff43c780);
            Ok(kilox_engine_control(e, MidletPause, IntPtr.Zero));
            Check(Tick(e).state == 3, "MIDlet pause");
            Ok(kilox_engine_control(e, Pause, IntPtr.Zero));
            Check(Tick(e).execution == 4, "Emulation pause");
            Export(e);
            Ok(kilox_engine_control(e, Resume, IntPtr.Zero));
            Ok(kilox_engine_control(e, Start, IntPtr.Zero));
            Check(Tick(e).state == 2, "MIDlet resume");
            Pixel(e, 20, 180, 0xffc760cb);
            Ok(kilox_engine_control(e, Destroy, IntPtr.Zero));
            Check((Tick(e).flags & 2) != 0, "Pending destroy");
        } finally {
            Ok(kilox_engine_destroy(ref e));
        }
        Check(e == IntPtr.Zero, "Engine slot still live");
        Console.WriteLine("PASS C# features={0} launch={1}", features, launch);
    }
}
