# SPDX-License-Identifier: GPL-3.0-only
"""Run the clean-room fixture suite through a built x86-64 Libretro library."""

import ctypes as c
import hashlib
import shutil
import sys
from array import array
from pathlib import Path
from tempfile import TemporaryDirectory

FIXTURES = Path(__file__).resolve().parents[3] / "tests/fixtures"
FORM = "lcdui-form-command-48_0.jar"
TILES = "classlib-game-48_0.jar"
MIDI = "midi-rms-48_0.jar"
WORLD = "m3g-world.jar"
TICKS = 64
WIDTH, HEIGHT = 240, 320
AUDIO_FRAMES = 735


class GameInfo(c.Structure):
    _fields_ = [("path", c.c_char_p), ("data", c.c_void_p), ("size", c.c_size_t), ("meta", c.c_char_p)]


class SystemInfo(c.Structure):
    _fields_ = [("name", c.c_char_p), ("version", c.c_char_p), ("extensions", c.c_char_p),
                ("needs_path", c.c_bool), ("blocks_extraction", c.c_bool)]


class Geometry(c.Structure):
    _fields_ = [(name, c.c_uint) for name in ("width", "height", "max_width", "max_height")]
    _fields_.append(("aspect", c.c_float))


class Timing(c.Structure):
    _fields_ = [("fps", c.c_double), ("sample_rate", c.c_double)]


class AvInfo(c.Structure):
    _fields_ = [("geometry", Geometry), ("timing", Timing)]


class Frontend:
    def __init__(self, library, directory):
        self.core = c.CDLL(str(library.resolve()))
        self.core.retro_load_game.argtypes = [c.POINTER(GameInfo)]
        self.core.retro_load_game.restype = c.c_bool
        self.core.retro_get_system_info.argtypes = [c.POINTER(SystemInfo)]
        self.core.retro_get_system_av_info.argtypes = [c.POINTER(AvInfo)]
        for name in ("init", "run", "unload_game", "deinit", "get_system_info", "get_system_av_info"):
            getattr(self.core, f"retro_{name}").restype = None

        system = directory / "system"
        (system / "kilox").mkdir(parents=True, exist_ok=True)
        shutil.copyfile(FIXTURES / "embedding-sine.sf2", system / "kilox/soundfont.sf2")
        self.save = directory / "saves"
        self.save.mkdir(exist_ok=True)
        self.directories = {9: self.c_path(system), 31: self.c_path(self.save)}
        self.callbacks = []
        # Kilox's logging format supplies two varargs, both passed in integer
        # registers by the Windows and System V x86-64 ABIs.
        self.log_callback = c.CFUNCTYPE(None, c.c_int, c.c_char_p, c.c_int, c.c_void_p)(self.log)
        self.register("environment", c.c_bool, (c.c_uint, c.c_void_p), self.environment)
        self.register("video_refresh", None, (c.c_void_p, c.c_uint, c.c_uint, c.c_size_t), self.video)
        self.register("audio_sample_batch", c.c_size_t, (c.POINTER(c.c_int16), c.c_size_t), self.audio)
        self.register("input_poll", None, (), self.poll)
        self.register("input_state", c.c_int16, (c.c_uint,) * 4, self.input_state)

    @staticmethod
    def c_path(path):
        return c.create_string_buffer(str(path).encode("utf-8"))

    def register(self, name, result, args, function):
        callback_type = c.CFUNCTYPE(result, *args)
        callback = callback_type(function)
        self.callbacks.append(callback)
        setter = getattr(self.core, f"retro_set_{name}")
        setter.argtypes = [callback_type]
        setter.restype = None
        setter(callback)

    def environment(self, command, data):
        if command in self.directories:
            c.cast(data, c.POINTER(c.c_void_p))[0] = c.addressof(self.directories[command])
            return True
        if command == 27:
            c.cast(data, c.POINTER(c.c_void_p))[0] = c.cast(self.log_callback, c.c_void_p)
            return True
        return command == 10 and c.cast(data, c.POINTER(c.c_int))[0] == 1

    def log(self, level, fmt, length, text):
        if fmt == b"%.*s\n":
            self.logs.append((level, c.string_at(text, length).decode("utf-8", errors="replace")))

    def video(self, data, width, height, pitch):
        if data and (width, height, pitch) == (WIDTH, HEIGHT, WIDTH * 4):
            self.frame = c.string_at(data, pitch * height)
            self.video_count += 1

    def audio(self, samples, frames):
        if samples and frames == AUDIO_FRAMES:
            self.audio_count += frames
            self.peaks[self.tick] = max(abs(samples[i]) for i in range(frames * 2))
        return frames

    def poll(self):
        self.tick += 1

    def input_state(self, port, device, index, button):
        if (port, index) != (0, 0):
            return 0
        if device == 1 and button == self.button and 4 <= self.tick <= 6:
            self.down_queries += 1
            return 1
        if device == 6 and button == 2 and self.use_pointer and self.tick == 12:
            self.pointer_queries += 1
            return 1  # Normalized X and Y stay at 0, the center of the image.
        return 0

    def play(self, fixture, button, with_pointer=False, load_by_path=False):
        self.tick = self.video_count = self.audio_count = self.down_queries = self.pointer_queries = 0
        self.frame = self.before_input = None
        self.logs, self.peaks = [], {}
        self.button, self.use_pointer = button, with_pointer
        path = FIXTURES / fixture
        jar = None if load_by_path else c.create_string_buffer(path.read_bytes())
        info = GameInfo(str(path).encode("utf-8"), c.addressof(jar) if jar is not None else None,
                        c.sizeof(jar) - 1 if jar is not None else 0, None)
        assert self.core.retro_load_game(c.byref(info)), (fixture, self.logs)
        del jar  # The frontend's content buffer lives only through load.
        av = AvInfo()
        self.core.retro_get_system_av_info(c.byref(av))
        assert (av.geometry.width, av.geometry.height, av.geometry.aspect) == (WIDTH, HEIGHT, 0.75)
        assert (av.timing.fps, av.timing.sample_rate) == (60.0, 44_100.0)
        for tick in range(1, TICKS + 1):
            self.core.retro_run()
            if tick == 3:
                self.before_input = self.frame

        assert self.tick == self.video_count == TICKS, (fixture, self.tick, self.video_count, self.logs)
        assert self.audio_count == TICKS * AUDIO_FRAMES, (fixture, self.audio_count)
        assert self.down_queries == 3 and self.pointer_queries == int(with_pointer)
        assert all(level < 3 for level, _ in self.logs), (fixture, self.logs)
        self.core.retro_unload_game()
        self.core.retro_run()
        assert (self.video_count, self.audio_count) == (TICKS, TICKS * AUDIO_FRAMES)

        before = array("I", self.before_input)
        after = array("I", self.frame)

        def pixel(pixels, x, y):
            return pixels[y * WIDTH + x] & 0xFFFFFF

        if fixture == FORM:
            assert len(set(after)) > 1 and before != after, "Apply softkey did not change the Form"
        elif fixture == TILES:
            assert [pixel(before, x, y) for x, y in [(0, 0), (2, 0), (2, 2)]] == [0xFF0000, 0x00FF00, 0x0000FF]
            assert pixel(after, 2, 0) == 0xFF0000, "Animated tile did not receive numeric 1"
        elif fixture == MIDI:
            assert set(after) == {0xFF000000}, "Audio-only fixture inherited another game's screen"
            assert all(self.peaks[tick] > 0 for tick in (20, 35, 50)), self.peaks
        elif fixture == WORLD:
            assert [pixel(after, x, y) for x, y in [(0, 0), (32, 32), (12, 32)]] == [0x102030, 0xF01414, 0x20C830]
            assert pixel(before, 70, 0) == 0 and pixel(after, 70, 0) == 0xFFFFFF, "Pointer marker missing"
        if fixture != MIDI:
            assert set(self.peaks.values()) == {0}, (fixture, self.peaks)
        print(f"PASS {fixture}: {TICKS} video, {self.audio_count} stereo PCM, "
              f"{len(set(after))} colors, PCM peak {max(self.peaks.values())}, "
              f"joypad queried, pointer {'queried' if with_pointer else 'idle'}")


def main(library):
    with TemporaryDirectory(prefix="kilox-libretro-smoke-") as directory:
        host = Frontend(library, Path(directory))
        assert host.core.retro_api_version() == 1
        info = SystemInfo()
        host.core.retro_get_system_info(c.byref(info))
        assert info.name == b"Kilox" and info.version and info.extensions == b"jar" and not info.needs_path
        for fixture, button in [(FORM, 1), (TILES, 14), (MIDI, 8), (WORLD, 8)]:
            host.core.retro_init()
            host.play(fixture, button, with_pointer=fixture == WORLD, load_by_path=fixture == WORLD)
            host.core.retro_deinit()
            # deinit clears callbacks. A fresh frontend always registers them before init.
            if fixture != WORLD:
                host = Frontend(library, Path(directory))

        digest = hashlib.sha256((FIXTURES / MIDI).read_bytes()).hexdigest()
        rms = host.save / "kilox" / f"{digest}.rms"
        assert b"\x0b\x16\x21" in rms.read_bytes()
        saved = rms.stat().st_mtime_ns, rms.read_bytes()
        host = Frontend(library, Path(directory))
        host.core.retro_init()
        host.play(TILES, 14)
        host.play(MIDI, 8)
        host.play(FORM, 1)
        host.core.retro_deinit()
        assert (rms.stat().st_mtime_ns, rms.read_bytes()) == saved, "existing RMS was rewritten"
        print("PASS same-instance switch tiles -> MIDI/RMS -> Form, RMS preserved across reload")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
