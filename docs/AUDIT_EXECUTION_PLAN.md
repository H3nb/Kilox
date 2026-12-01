# Kilox — Master Audit & Rencana Eksekusi Terstruktur untuk Agen AI

Dokumen ini menyatukan seluruh hasil audit kode sumber Kilox (Tahap 1: Inti VM & Arsitektur; Tahap 2: Standar Rust API, Spesifikasi JSR & Kesiapan Lintas Platform; Tahap 3: Grafik 2D/3D; Tahap 4: Nokia UI API 1.0–2.0) menjadi **6 Work Package (WP-1 hingga WP-6)** yang berurutan, atomik, dan siap dikerjakan oleh agen AI coding tanpa menimbulkan kontradiksi lintas-sesi.

---

## 0. Aturan Kerja Wajib untuk Agen AI (Non-Negotiable)

Setiap sesi agen AI yang mengerjakan item di dokumen ini **WAJIB** mematuhi aturan berikut sebelum menyentuh kode:

1. **Clean-Room & Lisensi:** Seluruh kode baru berlisensi `GPL-3.0-only`, ditulis murni dari spesifikasi publik (JVMS, JSR, Javadoc publik). Dilarang menyalin atau menerjemahkan kode dari emulator lain.
2. **Keamanan Memori:** Pertahankan `#![forbid(unsafe_code)]` di seluruh crate workspace. Jangan menambahkan `unwrap()`/`expect()`/`panic!()` baru di jalur produksi—kembalikan `Result` atau `ExecutionError`.
3. **Satu Arah Arsitektur (Anti-Kontradiksi):**
   - **Kelas murni Java baru wajib masuk `classlib/src/`** (dibangun lewat `python tools/build_classlib.py`), dan hook level rendah wajib lewat `src/execution/natives.rs` (`Op::NativeCall`). **Dilarang** menambah varian `ClassId`, `Op`, atau `ObjectBody` baru untuk kelas standar Java/JSR/Vendor.
   - **Dilarang menambah konstanta `*_RUNTIME_VERSION` baru** di `src/execution/checkpoint/`.
   - **Jaga ukuran file < 600–800 baris.** Jangan memperbesar file monolit (`interpreter.rs`, `ui.rs`, `verify.rs`, `bundle.rs`); ekstrak submodule bila perlu.
   - **Jangan bocorkan API OS (`std::fs`, `std::net`, `std::thread`, windowing, audio device)** ke crate inti (`kilox`, `kilox-host`, `kilox-classfile`, `kilox-graphics`, `kilox-3d`).
4. **Satu Task per PR/Commit:** Kerjakan maksimal 1–2 sub-task (`T*.*`) per iterasi, lengkapi dengan unit/integration test regresi, lalu jalankan gerbang verifikasi berikut sebelum melapor selesai:
   ```sh
   python tools/build_classlib.py --check   # wajib jika menyentuh classlib/src/
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --locked -p kilox-host -p kilox-graphics -p kilox-3d -p kilox-audio -p kilox-desktop
   cargo test --locked --test classlib_runtime_tests --test session_tests --test nokia_graphics_tests
   ```

---

## 1. Peta Work Package & Urutan Ketergantungan

| WP | Fokus Utama | Prioritas | Ketergantungan | Estimasi Agen AI (Sesi & Waktu) | Risiko Regresi |
| --- | --- | --- | --- | --- | --- |
| **WP-1** | Perbaikan Bug Kebenaran Inti, GC, Refleksi & Grafik Kritis | P0 (Selesai) | Tidak ada | 5 sesi · ~30–90 menit | Rendah |
| **WP-2** | Optimasi Performa Heap, Scheduler, Audio & Rasterizer 3D | P1 (Selesai) | WP-1 | 4–6 sesi · ~1,5–3 jam | Sedang (T2.1 heap) |
| **WP-3** | Kesiapan Lintas Platform (`'static + Send`, `kilox-host`, FFI) | P1 (Selesai) | WP-1 | 3–4 sesi · ~1–2 jam | Rendah (dipandu `rustc`) |
| **WP-4** | Penyatuan Pipeline 3D (`Renderer3d`) & Celah M3G / GLES / Mascot | P1–P2 (Selesai) | WP-1, WP-3 | 4–6 sesi · ~2–4 jam | Sedang (T4.3 MBAC/MTRA) |
| **WP-5** | Dukungan Bertahap Nokia UI 1.0 → 1.6 (& Selektif 2.0) | P2 | WP-1, WP-3 | 5–7 sesi · ~2–4 jam | Rendah (mayoritas Java) |
| **WP-6** | Dekomposisi Monolit (`kilox-vm` / `kilox-midp`) & Pensiun Legacy | P2 (Selesai*) | WP-2, WP-3 | 6–10 sesi · ~3–6 jam | Tinggi (banyak file) |

---

## WP-1: Perbaikan Bug Kebenaran Inti, GC, Refleksi & Grafik Kritis (P0 — Selesai)

**Tujuan:** Menutup bug fungsional nyata, celah OOM palsu, konflik kode dua agen, dan alokasi piksel boros sebelum melakukan refactor besar.

### [Selesai] T1.1 — Lengkapi Cakupan GC Pre-Flight pada `Op::NativeCall`
- **Masalah:** `src/execution/gc.rs:201-208` hanya menangani `NativeId::M3gZlibInflate` dan `NativeId::FloatParse`. `NokiaCreateImage` (`src/execution/natives/nokia.rs:11-29`) dan `MascotLoadFigure` (`src/execution/natives/mascot.rs:67-82`) mengalokasi `Image`/`IntArray` tanpa memicu GC pre-flight, sehingga dapat gagal `ImageLimitExceeded`/`ArrayLimitExceeded` palsu saat heap penuh.
- **Aksi:** Tambahkan cabang `AllocationNeed::Image(...)` untuk `NativeId::NokiaCreateImage` dan `AllocationNeed::Array(...)` untuk `NativeId::MascotLoadFigure` di `src/execution/gc.rs::allocation_need()`.
- **Kriteria Selesai:** Tambah tes regresi yang mengisi heap hingga mendekati batas dengan objek mati, lalu memanggil `DirectUtils.createImage` dan `Figure` loader; keduanya harus memicu GC dan berhasil tanpa OOM palsu.

### [Selesai] T1.2 — Perbaiki Titik Buta `Class.forName` terhadap `classlib/`
- **Masalah:** `src/execution/classlib.rs:19-70` hanya memuat kelas dari `kilox-classlib.jar` yang direferensikan secara statis di constant pool saat *prepare*. Game J2ME yang mengecek JSR lewat `Class.forName("javax.microedition.m3g.Graphics3D")` atau kelas vendor akan gagal `ClassNotFoundException` jika kelas itu tidak direferensikan statis.
- **Aksi:** Perluas `src/execution/class_reflection.rs` / `classlib.rs` agar saat `Class.forName` (atau deteksi keberadaan kelas) dipanggil, kelas bootstrap di `kilox-classlib.jar` dapat dikenali/dimuat secara konsisten, serta bersihkan dua workaround hardcoded di `classlib.rs:95-106` bila sudah tercakup.
- **Kriteria Selesai:** Tes integrasi memanggil `Class.forName` untuk kelas `classlib/` yang tidak direferensikan secara statis dan berhasil memperoleh mirror `Class`.

### [Selesai] T1.3 — Sinkronkan Properti Sistem JSR & Profil Perangkat
- **Masalah:** `src/execution/system.rs:78-84` dan `src/session/device.rs` belum mengiklankan `"microedition.m3g.version"` (padahal JSR-184 M3G sudah matang) maupun `"microedition.media.version"` dan `"com.nokia.mid.ui.version"`.
- **Aksi:**
  - Tambahkan `"microedition.m3g.version" => "1.1"` dan `"microedition.media.version" => "1.1"` pada `system.rs` / `DeviceProfile`.
  - Ikat `"com.nokia.mid.ui.version"` pada `DeviceProfile` (default `"1.1"` sampai WP-5 Tahap 1 selesai; **jangan** mengiklankan `"1.6"`/`"2.0"` pada profil keypad agar game tidak mematikan kontrol tombol).
  - Ubah `com.samsung.util.AudioClip.isSupported()` (`classlib/src/com/samsung/util/AudioClip.java:35-37`) menjadi `false` selama masih stub bisu, agar game beralih ke MMAPI yang benar-benar bersuara.
- **Kriteria Selesai:** Unit test di `src/session/device.rs` dan `tests/system_properties_guest.rs` memverifikasi nilai properti per profil perangkat.

### [Selesai] T1.4 — Satukan Konflik `DeviceControl` (Dua Agen)
- **Masalah:** `classlib/src/com/nokia/mid/ui/DeviceControl.java:11-31` memiliki body Java kosong non-`native`, bertabrakan dengan `src/execution/device_control.rs` (`setLights`) dan `src/execution/natives.rs:126-128` (`startVibra`, `stopVibra`, `flashLights`).
- **Aksi:** Ubah seluruh 4 metode di `DeviceControl.java` menjadi `public static native ...`, tambahkan `NativeId::NokiaDeviceSetLights` di `natives.rs`, pindahkan state backlight ke mekanisme yang konsisten, lalu hapus `src/execution/device_control.rs` setelah semua tes (`tests/device_lights_guest_tests.rs`) lulus.
- **Kriteria Selesai:** `device_control.rs` terhapus, `build_classlib.py --check` lulus, dan `device_lights_guest_tests` lulus penuh.

### [Selesai] T1.5 — Hapus Clone `Surface` Penuh di Jalur Draw & Tambah Guard `q == 0` 3D
- **Masalah:**
  - `src/execution/natives/nokia.rs:70` (`img.surface().clone()`) dan `src/execution/natives/m3g.rs:115,222` menyalin seluruh `Vec<u32>` piksel pada setiap panggilan draw/bind hanya untuk menghindari konflik borrow checker pada `machine.objects`.
  - `crates/kilox-3d/src/raster.rs:223-224` membagi `u /= q; v /= q;` tanpa memeriksa `q.abs() > 1e-12`.
- **Aksi:**
  - Gunakan split borrow pada `machine.objects` (`split_at_mut` berdasarkan urutan `img_idx` vs `g_idx`) di `natives/nokia.rs:70` (jika `img_idx == target_idx`, baru fallback clone) dan hindari clone berlebih di `natives/m3g.rs`.
  - Tambahkan guard `if q.abs() > 1e-12 { u /= q; v /= q; }` di `crates/kilox-3d/src/raster.rs:223`.
- **Kriteria Selesai:** Nol clone `Surface` pada kasus normal `src != dst`; tes `nokia_graphics_tests` dan `m3g_*_tests` lulus.

---

## WP-2: Optimasi Performa Heap, Scheduler, Audio & Rasterizer 3D (P1 — Selesai)

**Tujuan:** Menghilangkan bottleneck struktural terbesar yang menahan throughput game nyata (pasca-GC, multi-thread, 3D software, dan audio real-time).

### [Selesai] T2.1 — Ganti Lookup Heap `binary_search` ke *Slot-Indexed Generational Slab* O(1)
- **Masalah:** `src/execution/state.rs:351-363` (`object_index`) memakai indeks langsung `id.0 - 1` yang langsung rusak permanen begitu `gc.rs:850` (`objects.retain(...)`) menghapus 1 objek mati; semua lookup heap jatuh ke `O(log N)` binary search.
- **Aksi:** Ubah penyimpanan heap menjadi tabel slot (`Vec<Option<ObjectRecord>>` + `free_list: Vec<u32>` + `generation: u32` atau pemetaan indeks O(1) yang stabil selama objek hidup) sehingga setiap dereferensi objek selalu O(1) pasca-GC. Setelah O(1) stabil, hapus cache 2-slot `c0_id`/`c1_id` di `src/execution/hot_loop.rs:69-89`.
- **Kriteria Selesai:** Lookup tetap O(1) setelah ratusan siklus GC; seluruh `garbage_collection_tests` dan `execution_tests` lulus.

### [Selesai] T2.2 — Naikkan `SCHEDULER_QUANTUM` & Tambahkan *Priority Aging*
- **Masalah:** `SCHEDULER_QUANTUM = 32` (`src/execution.rs:172`) memotong `run_hot_burst` di `scheduler.rs:1423` setiap 32 instruksi saat >= 2 thread aktif. Selain itu, `scheduler.rs:1801-1837` memakai prioritas ketat tanpa *aging*, sehingga thread `MAX_PRIORITY` dalam *busy loop* membuat thread prioritas rendah mengalami *starvation* permanen.
- **Aksi:**
  - Naikkan `SCHEDULER_QUANTUM` ke `256` (atau `512` untuk burst non-blocking; pertahankan tes deterministik yang menguji kuantum dengan parameter/konfigurasi jika perlu).
  - Tambahkan mekanisme *aging* ringan di `select_next()` (misal menaikkan prioritas efektif thread yang terlewati beberapa siklus) agar thread prioritas rendah tetap mendapat giliran.
- **Kriteria Selesai:** Tambah tes `thread_priority_tests` yang membuktikan thread `NORM_PRIORITY` tetap maju saat thread `MAX_PRIORITY` melakukan loop ketat tanpa `sleep`.

### [Selesai] T2.3 — Optimasi Rasterizer 3D & Jejak Memori Frame
- **Masalah:**
  - `crates/kilox-3d/src/raster.rs:163-167` menghitung ulang 3 `edge_function` dari nol di tiap piksel.
  - `state.rs:57,85`: `Value` (16 byte) dibungkus `Option<Value>` di `locals` (membengkak hingga 24 byte/slot).
  - `crates/kilox-graphics/Cargo.toml` menarik `rawzip` hanya demi 1 panggilan `rawzip::crc32()` di `png_decode.rs:43`.
- **Aksi:**
  - Ubah loop segitiga `raster.rs` ke *incremental edge stepping* (`e0_row += step_y; e0 += step_x`).
  - Tambahkan varian `Value::Unset` (ganti `Vec<Option<Value>>` menjadi `Vec<Value>`) untuk menghemat ~33% cache frame.
  - Hapus dependensi `rawzip` dari `crates/kilox-graphics/Cargo.toml` dan ganti `rawzip::crc32()` di `png_decode.rs:43` dengan fungsi IEEE CRC32 internal ~15 baris.
- **Kriteria Selesai:** `kilox-3d` & `kilox-graphics` tests lulus dengan output piksel identik; `cargo tree -p kilox-graphics` tidak lagi memuat `rawzip`.

### [Selesai] T2.4 — Audio Real-Time Bebas Blocking & Sinkronisasi Pause MMAPI
- **Masalah:** `crates/kilox-audio/src/mixer.rs:508` memanggil `mutex.lock()` blocking di callback real-time `cpal`; `crates/kilox-desktop/src/audio.rs:79-105` mengalokasi 2 `Vec` setiap frame; dan jeda audio saat MIDlet di-pause baru ditangani di `kilox-desktop/src/audio.rs:75`, bukan di `HeadlessSession` (sesuai [JSR-135 MMAPI](https://docs.oracle.com/javame/dev-tools/jme-sdk-3.3/nb/html/mmapi.htm)).
- **Aksi:** Gunakan `try_lock()` (fallback *zero-fill* jika sedang kontensi) atau antrean perintah non-blocking pada `AudioRenderer`, gunakan ulang buffer `Vec` di `DesktopAudio`, serta pastikan `HeadlessSession` menghentikan/menjeda clock media saat `paused == true` agar konsisten di semua frontend.
- **Kriteria Selesai:** Audio tetap sinkron saat pause/resume di headless test maupun `kilox-desktop` tanpa blocking lock di audio callback.

---

## [Selesai] WP-3: Kesiapan Lintas Platform, Kontrak `kilox-host` & FFI (P1)

**Tujuan:** Membuat Kilox benar-benar siap di-embed oleh pengembang lain (dan agen AI mereka) ke Desktop, Android (Kotlin/UniFFI), iOS (Swift/UniFFI), dan WebAssembly, sejalan dengan [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html) dan pola [UniFFI](https://mozilla.github.io/uniffi-rs/) / [Libretro](https://www.retroreversing.com/libRetro).

### [Selesai] T3.1 — Jadikan `MidletRuntime` dan `HeadlessSession` Berstatus `'static + Send`
- **Masalah:** `HeadlessSession<'a>` (`src/session.rs:100`) dan `MidletRuntime<'a>` (`src/session/midlet.rs:165`) meminjam `jar: &'a [u8]`. Selama membawa lifetime `'a`, keduanya **tidak bisa** dibungkus UniFFI, C-ABI, JNI, `wasm-bindgen`, maupun dipindahkan ke background thread (`std::thread::spawn`).
- **Aksi:**
  - Ubah penyimpanan byte JAR menjadi `Arc<[u8]>` (atau `PackageArchive` berbasis `Arc<[u8]>`) agar `HeadlessSession` dan `MidletRuntime` tidak lagi memiliki parameter lifetime `'a`.
  - Tambahkan `+ Send` pada trait host di `kilox-host`: `HttpTransport: Send`, `PlatformRequestPolicy: Send`, `Renderer3d: Send`.
  - Tambahkan compile-time assertion test: `fn assert_send<T: Send + 'static>() {}` untuk `MidletRuntime` dan `HeadlessSession`.
- **Kriteria Selesai:** `MidletRuntime` lolos `assert_send::<MidletRuntime>()` dan seluruh suite `session_tests` / `kilox-desktop` lulus.

### [Selesai] T3.2 — Cabut `std::fs` dari Core VM (`RecordStorage` Trait)
- **Masalah:** `src/session/record_slot.rs` adalah **satu-satunya** pemakaian `std::fs` di seluruh 82,5 ribu baris core VM (`src/`), melanggar `AGENTS.md` dan memblokir `wasm32` / Android SAF / iOS sandbox. `crates/kilox-audio/src/lib.rs` juga punya 1 `std::fs` (`SoundBank::from_file`).
- **Aksi:**
  - Definisikan trait `pub trait RecordStorage: Send` (`load(&self) -> Result<Option<Vec<u8>>, ...>`, `save(&mut self, data: &[u8]) -> Result<(), ...>`) di `kilox-host`.
  - Pindahkan implementasi berbasis `std::fs` ke `crates/kilox-desktop/src/save.rs` (atau di balik feature `fs`).
  - Bungkus `SoundBank::from_file` di `kilox-audio` di balik feature `std-fs` (default aktif di desktop) dan pastikan `from_bytes(&[u8])` selalu tersedia.
- **Kriteria Selesai:** Core `kilox` (tanpa feature `fs`), `kilox-host`, `kilox-classfile`, `kilox-graphics`, dan `kilox-3d` memiliki **0** pemakaian `std::fs`.

### [Selesai] T3.3 — Rapikan API Publik Sesuai Rust API Guidelines & Siapkan `kilox-ffi`
- **Aksi:**
  - Tambahkan `#[non_exhaustive]` pada seluruh enum publik & error di `kilox-host` (`KeyInput`, `PointerInput`, `SurfaceError`, `HttpTransportError`, `PlatformRequestDisposition`, `TextureFormat3d`, dll.) dan `src/session/` (`SessionError`, `MidletError`, `MidletState`).
  - Batasi ekspor di `src/lib.rs`: ekspos facade publik yang bersih (`session`, `host`, `graphics`, `classfile`) dan sembunyikan internal `execution` / `class_library` (atau tandai `#[doc(hidden)]` sementara sebelum WP-6).
  - Lengkapi seluruh `Cargo.toml` dengan `rust-version`, `[features]` (`software-3d`, `legacy-checkpoint`, `fs`), serta metadata `repository`, `keywords`, `categories`.
  - Buat kerangka crate tipis `crates/kilox-ffi` (berbasis UniFFI atau C-ABI) yang mengekspos `create_runtime(jar_bytes, jad_bytes, width, height)`, `step_frame(dt_nanos)`, `send_key(...)`, `send_pointer(...)`, `framebuffer_argb()`, dan `pull_audio_pcm(...)`.
- **Kriteria Selesai:** `cargo doc --workspace --no-deps` bersih tanpa warning; `kilox-ffi` terkompilasi dan memiliki tes smoke end-to-end.

---

## [Selesai] WP-4: Penyatuan Pipeline 3D & Celah M3G / GLES / Mascot Capsule (P1–P2)

**Tujuan:** Menyatukan semua API 3D di atas satu backend trait `Renderer3d` (siap untuk GPU/HD backend host) dan menutup celah fitur 3D berdampak tertinggi.

### [Selesai] T4.1 — Satukan M3G, GLES & Mascot pada `Box<dyn Renderer3d + Send>`
- **Masalah:** `natives/m3g.rs:25` sudah memakai `Box<dyn Renderer3d>`, tetapi `state.rs:674`, `natives/gles.rs:174`, `natives/gles/texture.rs:46`, dan `natives/mascot.rs:106` meng-hardcode `kilox_3d::SoftwareRenderer3d` dan memelihara dua instance renderer terpisah di `IntMachine`.
- **Aksi:** Ganti `immediate_3d_renderer: Option<SoftwareRenderer3d>` dan renderer internal M3G dengan satu `Box<dyn Renderer3d + Send>` yang dapat disuntikkan oleh host (default `SoftwareRenderer3d::new()`). Tambahkan method trait yang dibutuhkan (misal `retain_textures` / `sync_texture_levels`) ke `kilox-host::Renderer3d` secara bersih.
- **Kriteria Selesai:** Zero referensi tipe konkret `SoftwareRenderer3d` di `natives/gles.rs`, `natives/mascot.rs`, dan `state.rs` (hanya di factory default).

### [Selesai] T4.2 — Hubungkan Fitur `kilox-3d` yang Sudah Ada ke JSR-239 OpenGL ES 1.1
- **Masalah:** `kilox-3d` sudah memiliki alpha test, fog (`Linear`/`Exp`), dan polygon offset, tetapi `classlib/src/javax/microedition/khronos/opengles/GlesState.java` dan `natives/gles.rs` belum mengekspos `glAlphaFunc`, `glFog`, dan `glPolygonOffset`.
- **Aksi:**
  - Tambahkan `FogMode::Exp2 { density: f32 }` ke `kilox-host/src/render3d.rs` dan `kilox-3d/src/raster.rs:429`.
  - Implementasikan `glAlphaFunc`, `glFogf`/`glFogfv`/`glFogx`, dan `glPolygonOffset` di `GlesState.java` + `KiloxGL.java` dan teruskan lewat `PipelineState3d` di `natives/gles.rs`.
  - Lanjutkan dengan `GL_COMBINE` texture environment dan `glCopyTexImage2D`/`glCopyTexSubImage2D` pada iterasi berikutnya.
- **Kriteria Selesai:** `tests/gles_guest_tests.rs` diperluas dengan verifikasi piksel untuk alpha testing, fog, dan polygon offset.

### [Selesai] T4.3 — Tambahkan `ActionTable` (MTRA) & Perluas Decoder MBAC Mascot Capsule v3
- **Masalah:** `classlib/src/com/mascotcapsule/micro3d/v3/ActionTable.java` belum ada sama sekali, dan `crates/kilox-3d/src/mascot/model.rs:24` hanya menerima tepat satu pola header MBAC v5 (`[77, 66, 5, 0, 2, 0|2, 3, 1]`).
- **Aksi:**
  - Tambahkan `ActionTable.java` dan `Figure.setPosture(ActionTable, int, int)` di `classlib/src/com/mascotcapsule/micro3d/v3/` sesuai [Javadoc Mascot Capsule v3](https://j2me-preservation.github.io/MascotCapsule/javadoc/).
  - Perluas `crates/kilox-3d/src/mascot/model.rs` untuk mendukung variasi MBAC (v2–v5, flat-colored/untextured, multi-pattern, authored normals) dan tambahkan parser MTRA untuk animasi bone/segment.
- **Kriteria Selesai:** `tests/mascot_guest_tests.rs` menguji pemuatan `ActionTable`, `setPosture`, serta model MBAC non-tekstur dan bertekstur.

---

## WP-5: Dukungan Bertahap Nokia UI API 1.0 → 1.6 (& Selektif 2.0) (P2)

**Tujuan:** Melengkapi ekosistem Nokia UI dari 1.0/1.1 hingga 1.6 secara bersih di `classlib/` + ekstensi minimal `kilox-host`, tanpa merusak kontrol game keypad klasik.

### T5.1 — Tuntaskan Nokia UI 1.0, 1.1 Penuh & 1.2 Inti (Target Profil `"1.2"`)
- **Aksi:**
  - **Audio 1.1:** Hubungkan `classlib/src/com/nokia/mid/sound/Sound.java` (`FORMAT_WAV`, `FORMAT_TONE` / OTT, dan konstruktor `(int freq, long duration)`) ke pipeline `kilox-audio` lewat `NativeRegistry`.
  - **DirectGraphics `byte[]`:** Lengkapi `TYPE_BYTE_1_GRAY_VERTICAL`, `TYPE_BYTE_2_GRAY`, dan `TYPE_BYTE_4_GRAY` di `DirectGraphicsImpl.java:170-204`, dan perbaiki interpretasi `transparencyMask` 8-bit (`baris 186`).
  - **Fitur 1.2:** Tambahkan `DirectUtils.getFont(int face, int style, int height)` (iklankan `com.nokia.mid.ui.customfontsize = "true"`), `com.nokia.mid.ui.Clipboard`, `com.nokia.mid.ui.TactileFeedback`, dan `SoftNotification` (terhubung ke trait opsional `HostExtras` di `kilox-host` dengan default no-op).
- **Kriteria Selesai:** Profil keypad Nokia dapat mengiklankan `com.nokia.mid.ui.version = "1.2"` dengan seluruh tes grafis, font, dan audio Nokia lulus.

### T5.2 — Bangun Nokia UI 1.4 & 1.6 untuk Profil Layar Sentuh (Target Profil `"1.6"`)
- **Aksi:**
  - **Ekstensi `kilox-host`:** Tambahkan `pointer_id: u8` (default `0`) pada `PointerInput`, tambahkan `DisplayOrientation` (`Portrait`/`Landscape`) + pembacaan tag JAD `Nokia-MIDlet-App-Orientation` ([Orientation API Docs](https://nikita36078.github.io/J2ME_Docs/docs/nokiaapi2/com/nokia/mid/ui/orientation/package-summary.html)), dan `set_virtual_keyboard(bool)` pada `HostExtras`.
  - **Pure Java di `classlib/src/`:**
    - Hidupkan `com.nokia.mid.ui.gestures.*` dengan recognizer pure-Java di atas event pointer (`TAP`, `DOUBLE_TAP`, `LONG_PRESS`, `DRAG`, `DROP`, `FLICK`, `PINCH`).
    - Tambahkan `com.nokia.mid.ui.frameanimator.*` (interpolasi gerak kinetik/linear murni Java).
    - Hidupkan `com.nokia.mid.ui.multipointtouch.*` dari `pointer_id` host, serta implementasikan `com.nokia.mid.ui.orientation.*`, `VirtualKeyboard`, `CategoryBar`, dan overlay ringan `TextEditor`/`CanvasItem`.
- **Kriteria Selesai:** Profil perangkat layar sentuh mengiklankan `"1.6"`; tes integrasi memverifikasi multi-touch, flick/tap gesture, rotasi orientasi + `Canvas.sizeChanged()`, dan `FrameAnimator`.

### T5.3 — Nokia UI 2.0 / Asha (Selektif Sesuai Kebutuhan)
- **Aksi:** Hanya tambahkan `com.nokia.mid.imagescale.ImageScaler` dan `com.nokia.mid.ui.locale` bila dipicu oleh MIDlet Asha nyata. Jangan memasukkan paket OS-spesifik berat (`voip`, `WLANState`, `ThemeManager`, `notifications`) ke core VM.

---

## [Selesai] WP-6: Dekomposisi Monolit, Pensiun Checkpoint Lama & Kebersihan Repo (P2)

**Tujuan:** Memangkas ~15.000+ baris boilerplate warisan Agen 1, mempercepat `cargo build` inkremental secara drastis, dan menyelaraskan struktur nyata dengan `AGENTS.md`.

### [Selesai] T6.1 — Feature-Gate & Isolasi Penuh `checkpoint/` (91 Versi)
- **Masalah:** `src/execution/checkpoint/` (5.687 LOC, 91 konstanta `*_RUNTIME_VERSION`) masih dirujuk 160+ kali di modul produksi (`ui.rs` 40, `session.rs` 25, `class_init.rs` 16, `form.rs` 15, `media/player.rs` 14).
- **Aksi:** Bungkus seluruh stack checkpoint lama di balik `#[cfg(feature = "legacy-checkpoint")]` (default non-aktif untuk build produksi baru, aktif di suite `checkpoint_tests`) sehingga pengembangan fitur baru tidak lagi tersandera skema versi lama.

### [Selesai: `Random`, `Hashtable`, `Vector`/`Stack`, `Layer`/`Sprite`; `RecordEnumeration` menyusul bersama `RecordStore`] T6.2 — Migrasi Kelas Murni Java Hardcoded Rust ke `classlib/src/`
- **Masalah:** `layer_sprite.rs` (2.669 LOC), `rms_enumeration.rs` (2.163 LOC), `http_connection.rs` (2.176 LOC), `string_buffer.rs` (1.469 LOC), `vector/` + `hashtable.rs` (2.125 LOC), `timer.rs` (1.034 LOC), dan `random.rs` (868 LOC) merakit bytecode manual di Rust—padahal `LayerManager.java` + `TiledLayer.java` hanya butuh 404 baris Java.
- **Aksi:** Migrasikan bertahap satu kelas per PR (urutan termudah & teraman: `Random` → `Vector`/`Stack` → `Hashtable` → `RecordEnumeration` → `Sprite`), hapus varian `Op`/`ClassId` terkait, dan pertahankan seluruh tes integrasi guest tetap hijau.

### [Selesai] T6.3 — Pecah Crate Akar menjadi `kilox-vm` dan `kilox-midp`
- **Aksi:**
  - Ekstrak `crates/kilox-vm` (bytecode, `verify`, `stack_map`, `prepare`, `bundle`, `state`, `gc`, `interpreter`, `hot_loop`, `scheduler`, `classlib`, `natives` registry trait) agar kompilasi ulang fitur MIDP/JSR tidak lagi mengompilasi ulang 82,5 ribu baris VM.
  - Ekstrak `crates/kilox-midp` (LCDUI, RMS, Media, M3G/GLES/Mascot/Nokia natives, `session`, `MidletRuntime`).
  - Pindahkan `src/execution/tests.rs` (6.363 LOC) ke direktori tes terpisah, dan perbarui `README.md` (yang saat ini masih menyebut 5 crate) serta `docs/architecture.md`.

---

## 2. Template Prompt Siap Pakai untuk Agen AI Coding

Salin dan ganti `[WP-X / TX.Y]` saat menugaskan agen AI Anda di repositori Kilox:

```text
Baca AGENTS.md dan bagian [WP-X / TX.Y] pada dokumen audit eksekusi ini.
Kerjakan HANYA sub-task [TX.Y] secara tuntas dengan aturan wajib berikut:
1. Pertahankan #![forbid(unsafe_code)] dan clean-room GPL-3.0-only.
2. Jangan menambah varian ClassId/Op baru untuk kelas murni Java (gunakan classlib/src/ + NativeRegistry) dan jangan menambah *_RUNTIME_VERSION checkpoint.
3. Tambahkan unit/integration test regresi yang membuktikan bug/celah di [TX.Y] benar-benar teratasi.
4. Jalankan verifikasi: cargo fmt --all -- --check, cargo clippy --workspace --all-targets -- -D warnings, python tools/build_classlib.py --check (jika menyentuh classlib), dan cargo test --locked untuk modul terkait.
5. Laporkan secara ringkas file yang diubah, hasil tes, dan apakah ada dampak ke sub-task berikutnya.
```

---

## 3. Referensi Resmi & Teknis Terverifikasi

1. [Rust API Guidelines Checklist — The Rust Library Team](https://rust-lang.github.io/api-guidelines/checklist.html)
2. [The UniFFI User Guide — Mozilla Cross-Platform Rust Bindings](https://mozilla.github.io/uniffi-rs/)
3. [Libretro Core/Frontend Architecture](https://www.retroreversing.com/libRetro) ([Technical Brochure PDF](https://www.libretro.com/wp-content/uploads/2014/03/RetroArch-Libretro-Technical-Brochure.pdf))
4. [JSR-139: Connected Limited Device Configuration (CLDC) 1.1](https://jcp.org/en/jsr/detail?id=139) & [JSR-202: Split Verifier / StackMap](https://jcp.org/en/jsr/detail?id=202)
5. [Oracle Learning Path: MIDlet Life Cycle (JSR-118 / MIDP 2.0)](https://www.oracle.com/technical-resources/articles/javame/midlet-lifecycle.html)
6. [JSR-184: Mobile 3D Graphics API (M3G)](https://www.jcp.org/en/jsr/detail?id=184) & [Oracle Java ME M3G Guide](https://docs.oracle.com/javame/dev-tools/jme-sdk-3.4/ecl/html/mobile3d.htm)
7. [JSR-239: Java Binding for the OpenGL ES API](https://jcp.org/en/jsr/detail?id=239)
8. [JSR-135: Mobile Media API (MMAPI) Support — Oracle](https://docs.oracle.com/javame/dev-tools/jme-sdk-3.3/nb/html/mmapi.htm)
9. [Nokia UI API 1.1 Documentation](https://nikita36078.github.io/J2ME_Docs/docs/Nokia_UI_API_1_1/) (`DirectGraphics`, `DeviceControl`)
10. [Nokia UI API 2.0 / Asha SDK Overview](https://nikita36078.github.io/J2ME_Docs/docs/nokiaapi2/index.html) & [Orientation API](https://nikita36078.github.io/J2ME_Docs/docs/nokiaapi2/com/nokia/mid/ui/orientation/package-summary.html)
11. [Mascot Capsule Micro3D v3 Javadoc](https://j2me-preservation.github.io/MascotCapsule/javadoc/) (`Util3D`) & [MBAC/MTRA Format Notes](https://minexew.github.io/2018/12/29/mascotcapsule.html)
