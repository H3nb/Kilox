# Kilox AI Execution Plan (Rencana Eksekusi Terstruktur untuk Agen AI)

**Versi:** 2.0 (4 Desember 2026)

**Berbasis pada:** Audit kode sumber `kilox` (12 crate, ~114.200 LOC Rust, 215 kelas `classlib/`), arsip referensi primer `J2ME-Documentation-References`, serta spesifikasi resmi CLDC 1.1 (JSR-139), MIDP 2.0/2.1 (JSR-118), JSR-120/205, JSR-82, JSR-135, JSR-184, JSR-239, Nokia UI 1.0–2.0, dan HI Corporation Micro3D V3.

**Target Jangka Panjang:** VM Java ME lintas-platform (Desktop, Android/iOS, Konsol, Web/WASM, Libretro/RetroArch) yang efisien, akurat, dan siap berekspansi ke multi-profil (**CLDC 1.0/1.1 → MIDP 2.0/2.1**, lalu **Keitai DoJa/Star** & **WIPI-Java** setelah MIDP matang).

**Posisi Dokumen:** Rencana eksekusi atomik untuk diserahkan satu per satu kepada Agen AI. Aturan clean-room, `GPL-3.0-only`, batas `unsafe` dan perlindungan tes mengikuti `AGENTS.md`.

---

## Cara Menggunakan Dokumen Ini Bersama Agen AI

Jangan pernah meminta Agen AI mengerjakan satu fase penuh sekaligus. **Serahkan tepat 1 sub-task (`P1.1`, `P1.2`, dst.) per sesi** menggunakan template prompt berikut:

```text
Baca AGENTS.md dan docs/KILOX_AI_EXECUTION_PLAN.md.
Kerjakan HANYA sub-task [KODE, misal: P1.2] secara lengkap.
Ikuti seluruh batasan implementasi, verifikasi terhadap spesifikasi primer yang dirujuk, dan jalankan semua perintah verifikasi sebelum selesai.
Jangan melakukan refactor di luar cakupan sub-task ini.
Laporkan: (1) file yang diubah, (2) hasil aktual setiap perintah verifikasi, dan (3) sisa catatan teknis jika ada.
```

---

## Peta Ketergantungan (Urutan Eksekusi Optimal)

```text
Fase 1 (Stabilisasi, WASM, & Pembersihan Utang Terbesar)
  P1.1 (Sinkronisasi Dokumen)
  P1.2 (WallClock + Host Locale + WASM CI) ──┐
  P1.3 (MSRV + Determinisme kilox-3d)        ├──► Fase 2 (Lintas-Platform & Quick Wins)
  P1.4a → P1.4b → P1.4c (Hapus               │      P2.1–P2.3 (kilox-libretro + RetroArch)
        codec checkpoint VM)               ──┤      P2.4 (Charset, DeviceProfile, keyRepeated, Shim)
  P1.5 (Lint Anti-Panic 5 Crate Bersih)      │
                                             └──► Fase 3 (Kempiskan kilox-vm → CLDC 1.1 Murni)
                                                    P3.1 (StringBuffer, Timer, RecordComparator)
                                                    P3.2 (Relokasi amr-nb & nanomp3 ke kilox-audio)
                                                    P3.3 (java.io & RecordEnumeration + kurangi panic)
                                                    P3.4 (Pisahkan build classlib-cldc vs classlib-midp)
                                                    P3.5 (Migrasi LCDUI + ikat TextBox/Gauge/CustomItem)
                                                           │
                                                           ▼
                                                  Fase 4 (Ekspansi JSR & API Vendor Lengkap)
                                                    P4.1 (Host Traits: JSR-120/205 SMS & JSR-82 Bluetooth)
                                                    P4.2 (JSR-135 MMAPI Penuh + Host Trait Video/Capture)
                                                    P4.3 (Penyempurnaan JSR-184 M3G & Mascot Capsule V3)
                                                    P4.4 (Nokia UI 1.0–2.0 Non-OS + Multi-Touch)
                                                    P4.5 (Vodafone/Siemens Audio-2D & Sandboxed JSR-75)
                                                           │
                                                           ▼
                                                  Fase 5 (Performa, Save State Modern, & Multi-Profil)
                                                    P5.1 (Benchmark A.2)
                                                    P5.2 (Evaluasi Penyatuan Dual-Interpreter)
                                                    P5.3 (Save/Load State Modern + retro_serialize)
                                                    P5.4 (Ekspansi Profil Baru: kilox-doja → kilox-wipi)
```

---

## FASE 1 — Stabilisasi Fondasi, Kesiapan Web/WASM, & Pembersihan Utang Terbesar

**Selesai.** Seluruh tugas P1.1 hingga P1.5 telah diverifikasi.

### `P1.1` · Sinkronisasi Dokumen Sumber Kebenaran
- **Status:** Selesai. Checkout memiliki 12 crate dan 215 sumber Java. Semua 25 tautan lokal pada empat dokumen utama terverifikasi, termasuk panduan Android.
- **Tujuan:** Menghilangkan *AI context drift* agar seluruh sesi AI membaca fakta arsitektur yang seragam.
- **File Target:** `README.md`, `AGENTS.md`, `docs/README.md`, `docs/roadmap.md`, rencana ini, dan [review arsitektur](KILOX_ARCHITECTURE_REVIEW.md).
- **Keputusan Implementasi:**
  1. Di `README.md`: ganti referensi usang `WP-4`/`WP-5` (`WP-1`–`WP-6`) agar menunjuk ke rencana aktif, dan perbaiki tautan `android/README.md` bila direktori `android/` terpisah.
  2. Di `docs/roadmap.md`: perbarui `193 classes` → `215 classes` sesuai `classlib/src/`.
  3. Perbarui path modul VM di `AGENTS.md` dan dokumentasikan target inti murni **CLDC 1.0/1.1** dengan profil pluggable. MIDP menjadi profil pertama, diikuti DoJa dan WIPI-Java. CLDC 8 dan WIPI-C berada di luar cakupan.
  4. Daftarkan rencana ini dan review arsitektur di `AGENTS.md` dan `docs/README.md`. Batasi perubahan pada dokumentasi.
- **Verifikasi & DoD:**
  - `grep -rn "WP-4\|WP-5\|193 classes\|layer_sprite.rs" README.md AGENTS.md docs/roadmap.md` → 0 hasil.
  - Cocokkan jumlah crate, sumber Java, dan tautan lokal dengan checkout.

---

### `P1.2` · Hapus `SystemTime::now()`, Host-Injected `microedition.locale`, & CI `wasm32`
- **Status:** Selesai. Clock dan locale diverifikasi melalui MIDlet uji di MIDP dan FFI. Build WASM tanpa fitur default lulus secara lokal dan menjadi langkah wajib di CI.
- **Tujuan:** Mencegah panic runtime pada `wasm32-unknown-unknown` ([rust-lang/rust #48564](https://github.com/rust-lang/rust/issues/48564)), membuat `microedition.locale` disuntikkan oleh frontend sesuai spesifikasi MIDP, dan mengunci kompilasi WASM di CI.
- **File Target:**
  - `crates/kilox-midp/src/session/wall_clock.rs`
  - `crates/kilox-midp/src/session.rs` (sekitar baris 286–288, 1233)
  - `crates/kilox-midp/src/session/device.rs`
  - `crates/kilox-midp/src/session/midlet.rs`
  - `crates/kilox-ffi/src/lib.rs` (`EngineConfig`)
  - `crates/kilox-desktop/src/runner.rs`
  - `.github/workflows/rust.yml`
- **Keputusan Implementasi:**
  1. **Host-injected `WallClock`:** Tambahkan `pub initial_wall_clock_millis: Option<i64>` di `EngineConfig`. Hapus pemanggilan `std::time::SystemTime::now()` dari `kilox-midp` (fallback ke `WallClock::at(0)` bila host tidak memasoknya; host native seperti `kilox-desktop` yang menyuntikkan waktu OS saat startup).
  2. **Host-injected `microedition.locale`:** Tambahkan `pub locale: Option<String>` di `EngineConfig` (dan konfigurasi sesi `kilox-midp`).
     - [MIDP 2.0, `java.lang`, System Properties](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/lang/package-summary.html#package_description) menetapkan kode bahasa ISO-639 huruf kecil dengan kode negara ISO-3166 huruf besar dan varian opsional. Pemisahnya tanda hubung, misalnya `en-US` dan `id-ID`.
     - Normalisasi input frontend (`en_US` → `en-US`, trim spasi, validasi ASCII); jika `None` atau kosong, gunakan default **`"en-US"`** (termasuk pada `DeviceProfile::Generic`, agar game yang memanggil `.substring(0, 2)` pada `microedition.locale` tidak terkena `NullPointerException`).
  3. **CI WASM:** Tambahkan target `wasm32-unknown-unknown` di `.github/workflows/rust.yml` dan jalankan `cargo check --locked --target wasm32-unknown-unknown -p kilox-ffi --no-default-features`.
  4. **Batasan:** Jangan menambah dependensi crate waktu eksternal (`web-time`) ke crate inti.
- **Verifikasi & DoD:**
  - `grep -rn "SystemTime::now\|Instant::now" crates/kilox-vm/src crates/kilox-midp/src crates/kilox-ffi/src` → 0 hasil non-test.
  - `cargo check --locked --target wasm32-unknown-unknown -p kilox-ffi --no-default-features` lulus.
  - `cargo test --locked -p kilox-midp -p kilox-ffi --test wall_clock_tests` memverifikasi waktu awal dari host atau epoch nol, akumulasi `dt_nanos`, dan locale `en-US` atau `id-ID` melalui kode guest.

---

### `P1.3` · Determinisme `kilox-3d` & Evaluasi MSRV
- **Status:** Selesai. Regresi urutan retensi, format, lint, dan suite host/3D lulus. Rust 1.95.0 memeriksa seluruh workspace dengan semua fitur dan target Cargo pada Windows, serta FFI WASM tanpa fitur default.
- Cache tekstur software memakai `BTreeMap<TextureId, CachedTexture>`. Retensi berjalan menurut urutan kunci yang stabil. Alokasi piksel dan mipmap tetap fallible. Alokasi node pohon mengikuti allocator standar Rust.
- Metadata Cargo terkunci dengan semua fitur mencatat Rust **1.90** sebagai deklarasi tertinggi dependensi, dari `ordered-float 5.5.1` melalui `wgpu-hal 29.0.4`. Kode workspace menetapkan MSRV **1.95**. `kilox-vm` memakai `AtomicU64::try_update` di `next_host_object_scope`, dan JNI Android memakai `AtomicI64::try_update` untuk token sesi. Kedua metode stabil sejak [Rust 1.95](https://blog.rust-lang.org/2026/04/16/Rust-1.95.0/). Percobaan build Windows dan WASM dengan Rust 1.90 menghasilkan `E0658` pada pemanggilan di VM.

---

### `P1.4` · Penghentian Codec Checkpoint VM
**Selesai.** Save/load state ditangani di [P5.3](#p53--implementasi-saveload-state-modern-retro_serialize).

- **`P1.4a` — Migrasikan Tes Fungsional yang Memakai `checkpoint()` untuk Branching:**
  - **Selesai.** Migrasi mencakup 119 file tes di luar tiga suite checkpoint khusus. Cabang fungsional memakai `fork_detached()`, kelanjutan langsung, atau sesi baru dengan replay.
  - Verifikasi format, pemulihan lintas proses, dan kontrak khusus restore, termasuk pembaruan otoritas host, dipisahkan ke suite khusus dan blok fitur legacy untuk tahap penghapusan berikutnya.
  - Kelima batch lulus pada konfigurasi default dan konfigurasi legacy saat fitur itu masih tersedia.
- **`P1.4b` — Hapus Tes Khusus Legacy & Cabut Dev-Dependency:**
  - **Selesai.** Tiga suite khusus dan seluruh blok tes legacy dihapus. Aktivasi fitur legacy dicabut dari dev-dependency root untuk `kilox-midp` dan `kilox-vm`.
  - Seluruh 550 tes integrasi reguler dan 3.627 assertion sebelumnya tetap tercakup. Tes reguler juga memeriksa isi array maksimum, jejak Throwable dari `Thread(Runnable)`, keadaan frame saat panggilan tersuspensi, serta penolakan input kelas yang melebihi batas.
  - Pemindaian API legacy di `tests/` menghasilkan nol temuan. Format, Clippy workspace, pemeriksaan FFI pada WASM, dan seluruh tes workspace lulus.
- **`P1.4c` — Hapus Codec, API, Fitur Cargo, dan Langkah CI Legacy:**
  - **Selesai.** Codec VM dan MIDP, API checkpoint, dan konfigurasi build terkait telah dihapus. Fork terlepas, cakupan handle, urutan heap, clock virtual, dan RMS persisten tetap diuji.
  - Pemindaian menemukan nol referensi fitur di manifest, kode, tes, dan CI. Format, Clippy, build facade, WASM, Android ARM64, desktop GPU, dan Rustdoc lulus. Workspace mencatat 880 tes lulus dan tiga benchmark diabaikan.

---

### `P1.5` · Kunci Lint Anti-Panic di 5 Crate Bersih
- **Selesai.** Build produksi `kilox-3d`, `kilox-host`, `kilox-graphics`, `kilox-classfile`, dan `kilox-ffi` menerapkan `deny` untuk `clippy::unwrap_used`, `clippy::expect_used`, dan `clippy::panic`.
- Empat lokasi produksi ditangani melalui error bertipe pada pembacaan u16/u32 dan atribut ukuran JAR, serta pengembalian dini jika poligon tidak memiliki sisi yang terlihat.
- Format, Clippy produksi dengan fitur default dan semua fitur, Clippy workspace, build FFI WASM tanpa fitur default, dan tes terfokus lulus.

---

## FASE 2 — Target Lintas-Platform Tercepat (`kilox-libretro`) & Quick Wins Kompatibilitas

**Status:** Selesai. Validasi frontend melalui host C ABI tercakup di `P2.3`. Uji GUI RetroArch masih menunggu instalasi lokal.

### `P2.1` · Scaffolding `crates/kilox-libretro` (Video, Audio, Input)
- **Status:** Selesai. `kilox-libretro` menyediakan `cdylib` dan `rlib` dengan ABI C v1 di atas `KiloxEngine` tanpa dependensi eksternal baru. JAR dimuat dari byte frontend atau path UTF-8. Resolusi awal 240×320. Core berjalan pada 60 Hz dengan PCM stereo 44.100 Hz. RetroPad dan pointer primer memakai port 0. [Header Libretro resmi](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h).
- **Bukti:** Build DLL Windows, Clippy workspace dan check FFI WASM lulus. Empat tes memverifikasi pemetaan input, koordinat pointer, pemuatan JAR, keluaran pixel dan PCM pada 60 tick, serta reset dan unload. Host pengujian C ABI membuka DLL, menemukan 25 ekspor dan memeriksa callback video, audio serta log.

---

### `P2.2` · RMS Save, SoundFont, & Core Options di `kilox-libretro`
- **Status:** Selesai. `GET_SAVE_DIRECTORY` (31) memilih slot RMS per digest JAR sebelum boot. `GET_SYSTEM_DIRECTORY` (9) menyediakan dua lokasi SoundFont opsional. `SET_VARIABLES` (16) mendaftarkan profil, resolusi, locale, dan anggaran instruksi. `GET_VARIABLE` (15) membaca semuanya saat memuat konten. `GET_VARIABLE_UPDATE` (17) memicu pembacaan ulang anggaran instruksi saat frame berjalan. [Direktori sistem](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h#L820-L836) · [Core Options](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h#L927-L1012) · [Direktori save](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h#L1258-L1289).
- **Bukti:** Tes ABI memverifikasi resolusi dan locale guest, perubahan anggaran live, 60 frame video dan PCM, RMS lintas reload dan reset, serta PCM MIDI saat SoundFont valid. SoundFont hilang atau rusak tetap mengizinkan boot dan PCM. Build DLL, Clippy workspace dan target FFI WASM lulus. Uji frontend RetroArch masuk `P2.3`.

---

### `P2.3` · Validasi End-to-End RetroArch & Audit API `kilox-ffi`
- **Status:** Selesai. Host uji C ABI memuat DLL release Windows dan menjalankan `lcdui-form-command-48_0.jar`, `classlib-game-48_0.jar`, `midi-rms-48_0.jar`, dan `m3g-world.jar` masing-masing 64 tick. Pergantian konten dalam satu inisialisasi lulus dan RMS bertahan saat JAR dimuat ulang. Uji GUI RetroArch menunggu instalasi lokal.
- **Temuan:** Softkey Libretro kini mengaktifkan command MIDP melalui `KiloxEngine::activate_visible_command`. Fixture M3G memiliki manifest MIDlet dan menampilkan gambar hasil render melalui Canvas. [Panduan RetroArch dan uji release](../crates/kilox-libretro/README.md).

---

### `P2.4` · Quick Wins Kompatibilitas MIDlet Nyata (Charset, Profil, `keyRepeated`, Shim)
- **Status:** Selesai. Fixture guest mencakup keempat charset, urutan repeat, kemampuan profil, status izin, dan pemanggilan shim Motorola. Classlib reproducible, format, Clippy, FFI WASM, dan Android ARM64 lulus. Suite workspace mencatat 892 lulus dan 3 benchmark diabaikan. [Tes kompatibilitas](../tests/quick_compatibility_tests.rs).
- **Charset:** `String`, `InputStreamReader`, dan `OutputStreamWriter` berbagi Windows-1252, Windows-1251, Shift_JIS, serta GBK dengan pemetaan WHATWG dari `encoding_rs` yang sudah terkunci. ISO-8859-1 mempertahankan pemetaan Latin-1. [WHATWG Encoding Standard §9, §10.1 dan §12.3](https://encoding.spec.whatwg.org/).
- **Profil dan input:** Desktop dan Libretro menawarkan `NokiaS40`, `NokiaTouch`, dan `Siemens`. Hanya preset Nokia yang melaporkan batas kompatibilitas Nokia UI `1.1`. `NokiaTouch` menyediakan pointer MIDP. `Canvas.keyRepeated` mengikuti urutan event host. Desktop menghasilkan repeat dan FFI menerima injeksi. Android dan Libretro melaporkan repeat tidak tersedia. [MIDP Canvas, Event Delivery dan `hasRepeatEvents`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html).
- **Izin dan vendor:** `MIDlet.checkPermission` membaca status kebijakan adapter HTTP. Izin tak terdefinisi mengembalikan `0` dan status yang belum diketahui mengembalikan `-1`. Classlib menyediakan perilaku perangkat tanpa lampu untuk Motorola Fun Lights serta no-op Lighting dan Vibrator. Nilai numerik konstanta pola getar belum terverifikasi. [MIDP `checkPermission`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html#checkPermission(java.lang.String)) · [Motorola Fun Lights, Bab 30](https://web.mit.edu/21w.789/www/papers/Java_ME_Developer_Guide_for_MOTOMAGX.pdf#page=131).

---

## FASE 3 — Pengempisan `kilox-vm` Menuju Inti CLDC 1.1 Murni

> **Rasional:** Memisahkan `kilox-vm` (saat ini 79.348 baris / ~70% total Rust) dari kode MIDP dan codec audio membuat codebase mudah dipahami Agen AI, mempercepat kompilasi, dan menjadi syarat wajib sebelum Save State modern dan ekspansi multi-profil.

### `P3.1` · Migrasi Batch 1 (`RecordComparator`, `StringBuffer`, `Timer`) ke `classlib/src/`
- **Status:** Selesai. Classlib, format, Clippy, dan FFI Wasm lulus. Suite workspace mencatat 895 tes lulus dan 3 benchmark diabaikan, termasuk verifikasi RMS, salinan dan monitor `StringBuffer`, serta deadline dan pembatalan `Timer`.
- Deklarasi dan konstanta `RecordComparator` dimuat dari classlib. Identitas antarmuka RMS tetap dipakai oleh dispatch native. [JSR-118 RecordComparator, Field Detail dan Method Detail](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordComparator.html).
- `StringBuffer` merutekan kapasitas, mutasi, dan penguncian melalui `char[]` serta monitor Java. Konstruktor `String(StringBuffer)` mengambil snapshot tersinkron. [JSR-139 StringBuffer, Constructor dan Method Detail](https://nikita36078.github.io/J2ME_Docs/docs/cldc-1.1/java/lang/StringBuffer.html).
- `Timer` dan `TimerTask` menyimpan antrean di classlib. Worker Java menggunakan `Thread`, jam guest, dan `Object.wait(long)` yang deadline-nya dapat dibaca host. [JSR-118 Timer, schedule dan cancel](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/util/Timer.html) · [TimerTask, cancel dan scheduledExecutionTime](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/util/TimerTask.html).

---

### `P3.2` · Relokasi Dekoder Media (`amr-nb`, `nanomp3`, dll.) Keluar dari `kilox-vm`
- **Status:** Selesai. Graf dependensi `kilox-vm` bebas dari `amr-nb`, `nanomp3`, dan `kilox-audio`. Format, Clippy, Wasm, Android ARM64, tes audio/FFI dengan dan tanpa AAC, serta Libretro lulus. Suite workspace mencatat 896 tes lulus dan 3 benchmark diabaikan.
- `kilox-audio/src/decode/` memiliki dekoder dan probe AMR-NB, MPEG audio, WAV/GSM, iMelody, OTA, SMAF, SMF, ADTS dan ISO-BMFF. MIDP memasang `AudioDecoder` melalui layanan sesi dengan fitur default `kilox-audio` dimatikan. `kilox-vm` hanya bergantung pada kontrak `kilox-host` untuk dekode, dan tetap memiliki state `Player`, pembacaan stream guest, serta pemetaan error MMAPI.
- Batas sumber terenkode 4 MiB dan anggaran audio 16 MiB berada di kontrak bersama. Probe 3GPP `samr` tetap tersedia saat mixer AAC nonaktif. [JSR-135 Manager.createPlayer](https://docs.oracle.com/javame/config/cldc/opt-pkgs/api/mm/jsr135/javax/microedition/media/Manager.html) · [RFC 3839 §3](https://www.rfc-editor.org/rfc/rfc3839.html#section-3) · [RFC 4867 §§5.1 dan 5.3](https://www.rfc-editor.org/rfc/rfc4867.html#section-5).

---

### `P3.3` · Migrasi Batch 2 (`java.io` Streams & `RecordEnumeration`) + Pengurangan Panic
- **Status:** Selesai. Classlib reproducible (`401147` byte), format, Clippy workspace, FFI WASM tanpa fitur default, dan check Android ARM64 lulus. Suite workspace mencatat 897 tes lulus, 0 gagal, dan 3 benchmark GPU diabaikan.
- **Streams (`java.io`):** `ByteArrayInputStream`, `ByteArrayOutputStream`, `DataInput`/`DataInputStream`, `DataOutput`/`DataOutputStream`, `PrintStream`, dan `InputStreamReader` dipindahkan ke `classlib/src/java/io/` dengan hook `NativeRegistry` tipis (kebijakan buffer 1 MiB, sink `System.out`/`System.err`, dan dekoder charset bersama `legacy_charset.rs`). `data_input.rs`, `data_output.rs`, `print_stream.rs`, `input_stream_reader.rs`, dan `input_stream_reader_codec.rs` dihapus. [CLDC 1.1 `java.io`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/package-summary.html).
- **RMS Enumeration (`javax.microedition.rms`):** `RecordEnumerationImpl` dan `RecordStoreEvents` dipindahkan ke `classlib/src/javax/microedition/rms/` dengan tiga hook `NativeRegistry` (`RmsRecordIds`, `RmsStoreVersion`, `RmsStoreListeners`). `rms_enumeration.rs`, `rms_enumeration/`, `ObjectBody::RecordEnumeration`, `Op::RmsEnumeration`, dan 4 varian `ClassId` terkait dihapus. Seluruh file produksi yang disentuh (`rms.rs`, `rms_binding.rs`, `natives.rs`, `classlib.rs`, `program_inspection.rs`, `gc.rs`, `standard_streams.rs`, `legacy_charset.rs`) bebas dari `.unwrap()`/`.expect()`/`panic!()`/`unreachable!()`. [MIDP 2.0 `RecordEnumeration` & `RecordStore`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordEnumeration.html).

---

### `P3.4` · Pemisahan Bundel `classlib/` (`cldc`, `midp`, `shared-3d`)
- **File Target:** `tools/build_classlib.py`, `classlib/`, `crates/kilox-vm/src/execution/bundle.rs`.
- **Keputusan Implementasi:** Pisahkan build deterministik menjadi bundel `cldc` (`java.*`, `org.kilox.internal`), `midp` (`javax.microedition.*`, vendor MIDP), dan `shared-3d` (`com.mascotcapsule.*`). Ubah loader di `kilox-vm` agar menerima daftar bundel profil dari `kilox-midp` (fondasi *pluggable profile*).
- **Verifikasi & DoD:** `python tools/build_classlib.py --check` dan `cargo test --locked --workspace` lulus.

---

### `P3.5` · Migrasi Bertahap Widget LCDUI Keluar dari `ObjectBody` & Ikat `TextBox`/`Gauge`/`CustomItem`/`DateField`
- **File Target:** `classlib/src/javax/microedition/lcdui/*.java`, `crates/kilox-vm/src/execution/{ui,lcdui,form,form_binding,command,state}.rs`.
- **Keputusan Implementasi:** Pindahkan **1 widget per sesi** (`Alert` → `List` → `ChoiceGroup` → `TextField`/`StringItem` → `Form` → `Display`/`Canvas`) dan sekaligus hubungkan penuh `TextBox`, `Gauge`, `CustomItem`, dan `DateField` yang sudah ada di `classlib/` ke pipeline render & input `Display`/`Form`. Hapus varian terkait dari `ObjectBody` setiap kali satu widget selesai.
- **Verifikasi & DoD:** Seluruh tes LCDUI lama + tes regresi baru untuk `TextBox`, `Gauge`, `CustomItem`, dan `DateField` lulus.

---

## FASE 4 — Ekspansi API J2ME / JSR / Vendor Berbasis Host Trait & Black-Box

> **Prinsip Utama Fase 4:** Semua kemampuan yang menyentuh perangkat keras/OS eksternal (SMS, Bluetooth, Video, Kamera, Haptic, Clipboard, File) **wajib** melalui trait opsional di `kilox-host` (`Send`, zero `unsafe`) sehingga core tetap aman di WASM/Libretro, sementara frontend Android/Desktop dapat memasang implementasi nyata atau virtual.

### `P4.1` · JSR-120/205 (SMS/WMA) & JSR-82 (Bluetooth) via `kilox-host`
- **File Target:**
  - `crates/kilox-host/src/{messaging.rs,bluetooth.rs,lib.rs}`
  - `crates/kilox-ffi/src/lib.rs` (opsional setter di `EngineConfig`)
  - `classlib/src/javax/wireless/messaging/*.java`
  - `classlib/src/javax/bluetooth/*.java`
  - `crates/kilox-vm/src/execution/natives/{messaging,bluetooth}.rs`
- **Keputusan Implementasi:**
  1. **`MessageTransport: Send` (JSR-120/205):** Kontrak untuk `Connector.open("sms://...")`, kirim/terima `TextMessage` & `BinaryMessage`, serta dukungan `MessageListener`. Jika frontend tidak memasang adapter, tolak bersih dengan `SecurityException` (frontend juga dapat memasang adapter *virtual sandbox* untuk game lama yang memicu SMS offline).
  2. **`BluetoothTransport: Send` (JSR-82):** Kontrak untuk `LocalDevice`, `DiscoveryAgent` (inquiry/service search asinkron lewat scheduler), serta koneksi `btspp://` (RFCOMM) dan `btl2cap://` (L2CAP). Desain agar frontend Android bisa menyambungkannya ke Bluetooth OS, dan frontend Desktop/RetroArch bisa memetakannya ke LAN/WebSocket multiplayer virtual.
  3. **Kejujuran kapabilitas:** Iklankan properti JSR-120/205 (`wireless.messaging.sms.smsc`) dan JSR-82 hanya ketika adapter host terkait terpasang.
- **Verifikasi & DoD:** Tes integrasi menggunakan *mock transport* in-memory memverifikasi pengiriman/penerimaan `TextMessage`/`BinaryMessage` dan sesi loopback `DiscoveryAgent` + `btspp://` antar dua instance/endpoint, serta penolakan bersih saat adapter absen.

---

### `P4.2` · JSR-135 (MMAPI) Multimedia Penuh + Host Trait Video & Audio Capture
- **File Target:**
  - `crates/kilox-host/src/media.rs` (atau perluas `audio.rs`)
  - `crates/kilox-midp/src/session/device.rs` & `crates/kilox-vm/src/execution/system.rs`
  - `classlib/src/javax/microedition/media/control/*.java`
  - `crates/kilox-vm/src/execution/media/`
- **Keputusan Implementasi:**
  1. **Properti kapabilitas & kontrol audio pelengkap:** Ekspos `supports.mixing=true`, `audio.encodings`, `supports.audio.capture`, dan `supports.video.capture` (dinamis mengikuti adapter host yang terpasang). Lengkapi `MetaDataControl` dan `StopTimeControl`.
  2. **`AudioCapture: Send` (`RecordControl` / `capture://audio`):** Trait opsional di `kilox-host` untuk merekam aliran PCM dari mikrofon host.
  3. **`VideoDecoder: Send` & `CameraCapture: Send` (`VideoControl` / `video/3gpp`, `video/mp4`, `capture://video`):**
     - Mengapa lewat trait host? Dekoder H.263/MPEG-4/3GP *pure-Rust* tidak matang dan rawan masalah paten/ukuran biner WASM.
     - Implementasikan penuh `VideoControl` (`initDisplayMode`, `setDisplayLocation`, `setDisplaySize`, `setVisible`, `getSnapshot`) di `classlib/` + kompositor layar logis VM yang menarik frame ARGB dari `VideoDecoder`.
     - Jika frontend tidak memasang `VideoDecoder`, `Manager.createPlayer` untuk video gagal bersih dengan `MediaException` (game melewati *cutscene* tanpa crash).
- **Verifikasi & DoD:** Tes *mock* `VideoDecoder` memverifikasi render frame video ke koordinat `VideoControl` di `Canvas` dan `getSnapshot()`, plus tes penolakan bersih saat tanpa adapter.

---

### `P4.3` · Penyempurnaan JSR-184 (M3G 1.1) & Mascot Capsule Micro3D V3
- **Referensi Wajib:** Manual Jepang asli HI Corporation di `J2ME-Documentation-References/Documentation/MascotCapsule/` (jangan pakai terjemahan komunitas yang dikecualikan) dan spesifikasi JSR-184 M3G 1.1.
- **File Target:** `classlib/src/javax/microedition/m3g/*.java`, `classlib/src/com/mascotcapsule/micro3d/v3/*.java`, `crates/kilox-3d/src/mascot/`, `crates/kilox-vm/src/execution/natives/{m3g,mascot}.rs`, `crates/kilox-wgpu/src/render3d/`.
- **Keputusan Implementasi (Berbasis Kompas Game 3D Nyata):**
  1. **M3G 1.1:** Verifikasi dan perbaiki kekurangan nyata pada `SkinnedMesh` (transformasi tulang & bobot), `MorphingMesh`, `RayIntersection` (picking 3D akurat), `Sprite3D` (scaled & unscaled), serta *edge case* `Loader` (kompresi, referensi silang, animasi). Pastikan paritas piksel antara `SoftwareRenderer3d` dan `WgpuRenderer3d`.
  2. **Mascot Capsule V3 (tutup item `E.1`):** Perluas dukungan varian biner MBAC/MTRA yang ditemukan di game nyata, sempurnakan `ActionTable` (interpolasi keyframe), *sphere/environment mapping*, *toon shading*, dan *color-key transparency*.
  3. **Disiplin clean-room:** Setiap bug dari pengujian black-box game lokal wajib direproduksi ke fixture clean-room independen di `tests/`.
- **Verifikasi & DoD:** Suite regresi M3G & Mascot Capsule lulus identik pada backend software dan `wgpu`.

---

### `P4.4` · Nokia UI 1.0–2.0 (Non-OS) & Multi-Touch
- **Referensi Wajib:** [Nokia UI API 1.0–2.0](https://nikita36078.github.io/J2ME_Docs/docs/nokiaapi2/index.html) & arsip `J2ME_Docs`.
- **File Target:**
  - `crates/kilox-host/src/{input.rs,platform.rs}` (tambah varian `MultiPointerInput { id: u32, ... }`, callback opsional `DeviceFeedback` untuk getar/lampu, dan `ClipboardAccess`)
  - `crates/kilox-ffi/src/lib.rs` (tambah `send_multi_pointer(...)` tanpa merusak `send_pointer(...)`)
  - `classlib/src/com/nokia/mid/ui/**/*.java` & `classlib/src/com/nokia/mid/sound/*.java`
  - `crates/kilox-vm/src/execution/natives/nokia.rs`
- **Keputusan Implementasi:**
  1. **Nokia UI 1.0–1.1:** Audit penuh `DirectGraphics.drawPixels` & `getPixels` untuk format `TYPE_USHORT_4444_ARGB`, `TYPE_USHORT_565_RGB`, `TYPE_USHORT_1555_ARGB`, `TYPE_INT_8888_ARGB`, `TYPE_BYTE_1_GRAY`, termasuk kombinasi manipulasi (`FLIP_HORIZONTAL | ROTATE_90`, dst.); teruskan `DeviceControl.startVibra` & `setLights` ke callback host opsional.
  2. **Nokia UI 1.2–2.0 (hanya fitur non-OS):**
     - Implementasikan `TextEditor` (editor teks terintegrasi di atas `Canvas`/`CustomItem`), `DirectUtils.getFont`, dan `Clipboard` (melalui trait host opsional).
     - Hidupkan `MultipointTouch` dan `GestureRegistrationManager` / `GestureInteractiveZone` (tap, drag, pinch/flick dasar) dari event multi-touch `kilox-host` pada profil `NokiaTouch`.
  3. **Batas tegas (kecualikan fitur khas OS):** `SoftNotification` OS, `CategoryBar` native S40/Asha, dan integrasi status bar OS tetap dibiarkan sebagai *safe stub* dengan properti kapabilitas `"false"`.
- **Verifikasi & DoD:** Tes guest memverifikasi format piksel `DirectGraphics`, `TextEditor` pada `Canvas`, event `MultipointTouch` 2 jari, dan `GestureInteractiveZone` pada profil `NokiaTouch`.

---

### `P4.5` · Vendor Tambahan & JSR-75 Sandboxed (Sesuai Kebutuhan Katalog Nyata)
- **Keputusan Implementasi:**
  1. Sambungkan `com.vodafone.v10.sound.{Sound,SoundPlayer,SoundTrack}` dan `com.siemens.mp.game.{Melody,MelodyComposer}` ke pipeline `kilox-audio` (SMAF/MIDI/tone yang sudah ada).
  2. Tambahkan grafis Siemens (`com.siemens.mp.game.{ExtendedImage,GraphicObject,GraphicObjectManager,Sprite,TiledBackground}`) sesuai kebutuhan game Siemens klasik.
  3. Tambahkan trait opsional `VirtualFileSystem: Send` di `kilox-host` untuk menghidupkan JSR-75 `FileConnection` (`file:///root1/`) secara *sandboxed* (nol akses di luar direktori yang diberikan host).

---

## FASE 5 — Benchmark Terukur, Save State Modern, & Ekspansi Multi-Profil

### `P5.1` · Benchmark Performa Reproduktibel (Menutup Item `A.2`)
- **File Target:** `examples/bench_baseline.rs` (atau `benches/`) + `docs/benchmarks.md`.
- **Keputusan Implementasi:** Ukur `--release` pada fixture legal: throughput bytecode (instruksi/detik), jeda GC, waktu cold boot, frame time 2D (`TiledLayer`/`Sprite`), 3D software vs `wgpu`, dan latency pull audio mixer.

---

### `P5.2` · Evaluasi & Penyatuan Dual-Interpreter (`interpreter.rs` vs `hot_loop.rs`)
- **Keputusan Implementasi:** Gunakan baseline `P5.1`. Evaluasi penyatuan `interpreter.rs` (4.066 baris) dan `hot_loop.rs`+`hot_ops.rs` (2.762 baris) menjadi satu loop compact bytecode dengan *slow-path helper* ([Writing Interpreters in Rust](https://rust-hosted-langs.github.io/book/chapter-interp-vm-design.html)). Syarat terima: regresi throughput $\le 5\%$ dan 100% lulus tes paritas.

---

### `P5.3` · Implementasi Save/Load State Modern (`retro_serialize`)
- **Prasyarat Wajib:** `P1.4c` selesai dan struktur `ObjectBody` sudah stabil pasca-Fase 3.
- **Keputusan Implementasi:**
  1. Buat satu modul serialisasi biner ringkas (`crates/kilox-vm/src/snapshot.rs`) yang menyimpan: `ObjectHeap`, call frame & scheduler, virtual clock, serta state minimal surface/audio/3D target (cache GPU/tekstur dibangun ulang otomatis dari heap saat restore).
  2. **Kebijakan Pra-1.0:** Header berisi magic bytes + 1 `SNAPSHOT_SCHEMA_VERSION: u32` + `package_digest`. Tolak bersih jika versi berbeda—**dilarang** membuat tabel migrasi multi-versi sebelum rilis 1.0.
  3. Sambungkan ke `retro_serialize_size`, `retro_serialize`, dan `retro_unserialize` di `kilox-libretro`.

---

### `P5.4` · Ekspansi Profil Baru (Hanya Setelah MIDP Matang)
- **Prasyarat Wajib:** MIDP 2.0/2.1 + 3D + Audio sudah stabil pada katalog game nyata, dan `P3.4` (`classlib-cldc` terpisah) selesai.
- **Urutan Prioritas:**
  1. **`crates/kilox-doja` (NTT DoCoMo DoJa 1.0–5.x / Star):** Memakai ulang **CLDC 1.0/1.1** ([NTT DoCoMo DoJa-5.x Guide](https://www.docomo.ne.jp/english/binary/pdf/service/developer/make/content/iappli/technical_data/doja/jguidefordoja5_x_en_080527.pdf)), **Mascot Capsule V3**, dan **SMAF/MIDI**. Cukup tambahkan parser `.jam`, lifecycle `IApplication`, *Scratchpad* (di atas `RecordStorage`), dan `classlib-doja` (`com.nttdocomo.ui.*`).
  2. **`crates/kilox-wipi` (WIPI-Java saja):** Profil `org.kwis.msp.*` di atas `classlib-cldc`. **Tolak biner WIPI-C (ARM native)** dengan error terketik; jangan mencampurkan emulasi CPU ARM ke dalam Kilox.

---

## Gerbang Verifikasi Wajib (Setiap Commit)

```sh
# 1. Wajib jika classlib/ diubah:
python tools/build_classlib.py --check

# 2. Format & Lint:
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings

# 3. Validasi lintas-platform WASM (mulai P1.2):
cargo check --locked --target wasm32-unknown-unknown -p kilox-ffi --no-default-features

# 4. Pengujian:
cargo test --locked --workspace
```
