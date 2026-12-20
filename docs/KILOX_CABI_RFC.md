# SDK4B1 — Proposal arsitektur kilox-cabi

**Disetujui untuk SDK4B2**, termasuk pengecualian unsafe per item pada adapter. Acuan desain `11ee6688`.

## Adendum SDK5B-Fix

Tabel awal di bawah mendeskripsikan ABI 1.0. Untuk minor 1.1 gunakan
[header](../crates/kilox-cabi/include/kilox.h) dan [panduan](native-sdk.md#preview-11).
Semua layout lama dipertahankan. Kode status menentukan alur aplikasi.
Pesan diagnostik tersanitasi dapat berubah. Mismatch ABI tetap tidak menyentuh output.

## Keputusan yang diminta

| Pilihan yang diusulkan | Alasan | Biaya atau batas |
| --- | --- | --- |
| Satu adapter native MPL-2.0 dengan header manual, C11 dan C++17 | Satu kontrak untuk pemanggil native dan binding bahasa lain. Tidak perlu generator atau dependensi eksternal baru. | Setiap perubahan deklarasi wajib diperiksa terhadap binary dan layout Rust. |
| Izinkan `unsafe` hanya untuk item adapter yang diaudit | C membutuhkan dereferensi pointer asing dan pengalihan kepemilikan. | Pemanggil native tepercaya wajib memenuhi kontrak memori. Aplikasi yang membutuhkan isolasi menjalankan engine di proses terpisah. |
| Satu pemilik engine, satu konsumen audio eksklusif, tanpa callback asing | Tidak ada panggilan balik ke UI saat VM sedang dipinjam. | Host mengantrekan input dan mengoordinasikan penghentian perangkat. |
| Frame pinjaman sinkron, PCM milik host, hasil save berupa blob immutable | Menghindari salinan per frame dan serialisasi dua kali untuk mengetahui panjang save. | UI asinkron harus menyalin piksel. Setiap blob perlu dilepas. |
| ABI pratinjau 1.0 minimal dengan jalur Android ARM64 pertama | C dan C++ dapat membuktikan kontrak sebelum biaya integrasi tiap platform dikeluarkan. | Dukungan UI native, GPU langsung dan layanan perangkat menyusul sesuai kebutuhan konsumen. |

Persetujuan mencakup desain dan izin sempit untuk `unsafe` pada SDK4B2.
Persetujuan tidak mencakup penerbitan, dependensi eksternal, pengaktifan
`panic=abort` global atau pemulihan Player Android lama.

## 1. Batas komponen

```text
Frontend C/C++    Kotlin via bridge NDK    Swift    Flutter / C#
        \                 |                  |          /
                    kilox.h (ABI C native)
                             |
             kilox-cabi  staticlib / cdylib
               validasi, konversi, lifetime
                             |
                  kilox-ffi  safe Rust
                             |
                runtime, audio dan storage
```

- Crate usulan `crates/kilox-cabi` bergantung langsung hanya pada `kilox-ffi`
  dengan `default-features = false`. Teruskan `aac` dan `default-soundfont`
  secara eksplisit, aktifkan keduanya pada build default. Uji juga build minimal.
  Bangun artefak distribusi secara terisolasi dan periksa grafik fitur aktual
  agar `workbench` tidak ikut aktif akibat penyatuan fitur Cargo.
- `include/kilox.h` mendefinisikan kontrak publik. Dalam adapter, pisahkan
  representasi C dan pemetaan status, pemeriksaan buffer dan handle, operasi
  engine, serta jalur audio. Fungsi konversi biasa tetap safe Rust.
  Jangan ekspor objek Rust, vtable, `runtime_mut` atau representasi snapshot internal.
- [Boot](../crates/kilox-ffi/src/engine/boot.rs), [lifecycle dan save](../crates/kilox-ffi/src/engine.rs),
  [input](../crates/kilox-ffi/src/engine/input.rs), [video](../crates/kilox-ffi/src/engine/video.rs)
  dan [audio](../crates/kilox-ffi/src/engine/audio.rs) tetap dimiliki facade.
  Kekurangan semantik diperbaiki di facade dengan pengujian Rust terlebih dahulu.
  Desktop dan Libretro tetap konsumen tersendiri. Tidak ada ketergantungan pada GPL Player.
- Host mengelola window, skala layar, izin, file, jam monoton dan perangkat audio.
  MVP memakai renderer software, RMS dalam memori dan batas `frontend_defaults()`.
  Tidak memasang HTTP, socket, VFS, clipboard atau kebijakan peluncuran URL dari host.
  Tidak menerima function pointer atau `user_data`. Tidak ada JNI di adapter.

## 2. Kontrak biner dan evolusi

Gunakan ABI C platform target, `extern "C"` untuk C++, `__cdecl` pada Windows
dan makro visibilitas yang membedakan impor DLL, ekspor dan tautan statis.
Gunakan awalan `kilox_` untuk simbol dan `KILOX_` untuk konstanta. Gunakan
alignment alami tanpa packing, bitfield, parameter variadik atau struct by-value.
`size_t` hanya untuk ukuran buffer lokal. Semua nilai numerik lain berlebar tetap.
Tidak ada Rust enum, C enum, `long`, `bool` atau `wchar_t` pada batas ABI.

`kilox_abi_version()` mengembalikan `(major << 16) | minor`, awal `0x00010000`.
Cek sebelum memanggil fungsi lain. Major harus sama dan minor library minimal
sebesar minor yang diperlukan pemanggil. `create` memeriksa ulang sebelum membaca
konfigurasi. Simbol baru diperiksa sebelum digunakan oleh loader dinamis.
Konsumen bertaut langsung harus didistribusikan dengan library yang menyediakan
seluruh simbol yang diimpornya. Versi Cargo, ABI dan skema save berdiri sendiri.

- Tetapkan prefix v1 pada setiap target dengan ukuran struct v1 lengkap termasuk
  tail padding. Bekukan offset, alignment dan ukuran prefix lewat pemeriksaan C,
  C++ dan Rust. Perluasan minor hanya boleh menambah field **setelah** ukuran itu
  tanpa menaikkan alignment. Gunakan struktur baru bila syarat ini tidak terpenuhi.
- Pemanggil menginisialisasi seluruh field ke nol lalu mengisi `struct_size = sizeof(obj)`
  dalam byte, juga untuk output. Pointer harus menunjuk minimal ke field ukuran
  yang valid dan alokasi nyata sebesar ukuran yang diklaim. Tolak prefix terlalu
  pendek sebelum efek samping. Akses hanya field lengkap yang muat dalam kedua
  versi. Abaikan ekor asing, pertahankan ukuran milik caller, jangan membaca
  padding atau membentuk referensi Rust ke struct yang lebih besar dari alokasi.
- Field baru yang absen memakai default lama. Tolak flag input tak dikenal dan
  nilai reserved nonnol. Abaikan bit output baru yang tidak dimengerti.
  Mengubah unit, lifetime, nilai konstanta, makna default atau signature lama
  memerlukan major baru. Jangan mengirim dump struct native sebagai format file.

## 3. Sketsa header manual untuk SDK4B2

Deklarasi berikut memperlihatkan tipe dan arah data. Header produksi harus
menambahkan include guards, makro ekspor dan calling convention, pembungkus
C++, konstanta bernama untuk seluruh tabel serta contoh inisialisasi.

```c
#include <stdint.h>
#include <stddef.h>

typedef uint32_t KiloxStatus;
typedef struct KiloxEngine KiloxEngine;
typedef struct KiloxAudioPuller KiloxAudioPuller;
typedef struct KiloxBlob KiloxBlob;

typedef struct {
    uint32_t struct_size, code, message_len;
    char message[256];
} KiloxError;

typedef struct {
    uint32_t struct_size, width, height, midlet_number;
    uint32_t audio_rate_hz, flags;
    int64_t initial_epoch_ms;
    const uint8_t *locale;
    size_t locale_len;
} KiloxConfig;

typedef struct {
    uint32_t struct_size, state, execution, flags;
    uint32_t width, height;
    uint64_t generation;
} KiloxStep;

typedef struct {
    uint32_t struct_size, width, height, stride_pixels;
    uint64_t generation;
    const uint32_t *pixels;
    size_t pixel_count;
} KiloxFrame;

uint32_t kilox_abi_version(void);
KiloxStatus kilox_engine_create(uint32_t required_abi, const KiloxConfig *config,
    const uint8_t *jar, size_t jar_len, const uint8_t *jad, size_t jad_len,
    KiloxEngine **out_engine, KiloxError *out_error);
KiloxStatus kilox_engine_info(KiloxEngine *, uint32_t *out_rate_hz,
    uint32_t *out_features, uint8_t *digest, size_t digest_capacity);
KiloxStatus kilox_engine_advance(KiloxEngine *, uint64_t dt_ns, KiloxStep *, KiloxError *);
KiloxStatus kilox_engine_control(KiloxEngine *, uint32_t action, KiloxError *);
KiloxStatus kilox_engine_key(KiloxEngine *, int32_t code, uint32_t action);
KiloxStatus kilox_engine_pointer(KiloxEngine *, int32_t id, int32_t x, int32_t y,
    uint32_t action);
KiloxStatus kilox_engine_frame(KiloxEngine *, KiloxFrame *);
KiloxStatus kilox_engine_take_audio(KiloxEngine *, KiloxAudioPuller **out_audio);
KiloxStatus kilox_audio_pull(KiloxAudioPuller *, int16_t *pcm, size_t capacity_frames);
KiloxStatus kilox_audio_destroy(KiloxAudioPuller **);
KiloxStatus kilox_engine_save_state(KiloxEngine *, KiloxBlob **, KiloxError *);
KiloxStatus kilox_engine_export_rms(KiloxEngine *, KiloxBlob **, KiloxError *);
KiloxStatus kilox_blob_view(const KiloxBlob *, const uint8_t **data, size_t *len);
KiloxStatus kilox_blob_destroy(KiloxBlob **);
KiloxStatus kilox_engine_load_state(KiloxEngine *, const uint8_t *, size_t len,
    uint32_t *out_warnings, KiloxError *);
KiloxStatus kilox_engine_import_rms(KiloxEngine *, const uint8_t *, size_t len,
    KiloxError *);
KiloxStatus kilox_engine_destroy(KiloxEngine **);
```

### Nilai ABI yang dibekukan setelah review

Semua bit dihitung dari bit 0. Semua pemetaan dilakukan dengan pencocokan
eksplisit terhadap [tipe facade](../crates/kilox-ffi/src/types.rs).

| Bidang | Nilai dan perilaku |
| --- | --- |
| Config | Lebar dan tinggi logis wajib positif dan lolos batas core. Nomor MIDlet 1–65535, harus ada dalam paket. Profil awal Generic, key repeat aktif. `audio_rate_hz = 0` memilih 44100, selain itu core membatasi ke 8000–192000. Baca hasil lewat `info`. |
| Config flags | Bit 0 memakai epoch milidetik yang diberikan, termasuk nol. Bit 1 memilih `SoundBank::builtin()`, gagal `UNSUPPORTED` jika tidak dibundel. Tanpa bit ini tidak memilih bank. |
| Info | Bit 0 AAC tersedia, 1 SoundFont tersedia, 2 bank terpilih. Salin tepat 32 byte digest paket. Kapasitas lebih kecil gagal tanpa menulis sebagian. |
| Step state | 1 Booting, 2 Active, 3 Paused, 4 Destroyed. |
| Step execution | 1 Complete, 2 Quiescent, 3 BudgetExhausted, 4 Paused. Semuanya dapat dikembalikan bersama status OK. |
| Step flags | Bit 0 `is_booting()`, 1 `is_finished()`, 2 suara guest aktif. Suara aktif bisa menghasilkan sampel senyap. |
| Control | 1 pause emulasi, 2 resume emulasi, 3 request MIDlet pause, 4 request start, 5 request destroy bersyarat, 6 request destroy tanpa syarat, 7 invalidate presentation. |
| Key | 1 pressed, 2 released, 3 repeated. Kode J2ME bertanda, termasuk nilai negatif. |
| Pointer | 1 pressed, 2 dragged, 3 released. MVP hanya ID 0 lewat `send_pointer`. ID lain `UNSUPPORTED`. Host memetakan rotasi dan letterbox ke koordinat logis. Hormati ketersediaan pointer pada profil. |
| Load warnings | Bit 0 menyatakan audio gagal disinkronkan setelah restore berhasil. Nilai nol berarti tidak ada peringatan. |

### Status dan kesalahan

| Kode uint32 | Konstanta dengan awalan KILOX_ | Tindakan pemanggil |
| --- | --- | --- |
| 0 | OK | Output valid. Tetap baca flags langkah atau peringatan restore. |
| 1, 2, 3 | BAD_ARGUMENT, ABI_MISMATCH, STRUCT_TOO_SMALL | Perbaiki panggilan atau pasangan header dan library. |
| 4, 5, 6 | BUFFER_TOO_SMALL, UNSUPPORTED, NO_FRAME | Sediakan kapasitas, matikan fitur, atau tunggu frame berikutnya. |
| 7 | AUDIO_IN_USE | Lepas puller lama sebelum mengambil lagi. |
| 16, 17, 18 | INVALID_INPUT, INVALID_STATE, STARTUP_PENDING | Sesuai kategori facade. Startup normal melalui `advance` memakai flags langkah. |
| 19, 20, 21 | GUEST_FAULT, HOST, LIMIT | Periksa kesalahan guest, layanan host atau anggaran sumber daya. |
| 22, 23, 24 | STORAGE, SNAPSHOT, AUDIO | Pisahkan kegagalan data RMS, checkpoint dan playback. |
| 254, 255 | POISONED, INTERNAL | Hentikan penggunaan objek terdampak dan lakukan teardown. |

Petakan [ErrorKind](../crates/kilox-ffi/src/error.rs) ke 16–24 sesuai urutan
nama di atas. Varian baru yang belum dipetakan gagal tertutup dengan INTERNAL.
Pemanggil memperlakukan setiap status asing sebagai kegagalan. Jangan otomatis
mengulang `advance` yang gagal karena waktu atau guest mungkin sudah maju.

`out_error` opsional, milik pemanggil dan dapat digunakan saat belum ada engine.
Isi `code` sama dengan return value, teks UTF-8 maksimal 255 byte diakhiri NUL,
panjang tanpa NUL dan potong hanya di batas karakter. Pada sukses kosongkan pesan.
Gunakan deskripsi tetap yang disanitasi, tanpa dump JAR, path, password, RMS,
panic payload atau detail backtrace. Tidak ada penyimpanan error global atau TLS.
Jika prefix error sendiri terlalu kecil, cukup kembalikan STRUCT_TOO_SMALL.
Pada mismatch ABI jangan sentuh struct versi lain. Pemanggil menyiapkan slot
handle kosong sejak awal. Pada kegagalan tidak ada handle yang diterbitkan.
Output lain hanya boleh dipakai saat OK. Kosongkan pointer dan panjang frame
pada NO_FRAME jika struct valid.

## 4. Kepemilikan, thread dan siklus hidup

| Sumber daya | Pemilik dan akses | Batas validitas |
| --- | --- | --- |
| Config, JAR, JAD, locale, input save | Host, baca saja selama panggilan | Host boleh melepas setelah fungsi kembali. Adapter tidak menyimpan alamat. |
| Engine | Satu thread pemilik tetap, semua panggilan diserialkan termasuk query | Sampai `engine_destroy`. Jangan gunakan dari finalizer acak atau callback audio. |
| Frame | Pinjaman baca pada thread engine | Selesai digunakan sebelum **panggilan apa pun berikutnya pada engine yang sama**, termasuk query, pause, load dan destroy. |
| AudioPuller | Diambil oleh pemilik engine, diserahkan eksklusif ke satu konsumen perangkat | Setelah callback berhenti dan semua pull selesai, kembalikan ke thread pemilik untuk destroy. |
| Buffer PCM | Host, writable eksklusif selama satu pull | Dapat langsung dipakai kembali setelah pull. |
| Blob | Satu pemilik, boleh dipindahkan secara eksklusif ke worker penulis | Data tetap valid setelah engine maju atau dilepas, sampai `blob_destroy`. Jangan lepas selama ada pembaca. |

Setiap `T **out` untuk pembuatan harus menunjuk slot valid berisi NULL. Tolak
slot terisi tanpa menimpanya. `destroy(&slot)` mengosongkan slot saat mengambil
kepemilikan untuk drop. Mengulang pada slot NULL yang sama aman dan menghasilkan
OK. Alamat slot NULL gagal BAD_ARGUMENT. Salinan pointer lain tetap bisa menggantung.
Gunakan destroy dari **instans library yang membuat handle**, jangan gunakan
`free`, `delete` atau allocator bahasa host. Jangan unload library sampai semua
handle termasuk blob selesai dilepas.

### Urutan frontend yang direkomendasikan

1. Cek ABI, buat config dan slot kosong, panggil `create` dengan byte JAR dan
   JAD opsional. Pemetaan ke `prepare_runtime` menjaga kesempatan impor RMS.
   Jangan menjalankan guest otomatis saat konstruksi adapter.
2. Ambil digest dan sample rate aktual, impor RMS jika ada sebelum boot, pause
   atau restore. Ambil puller bila perlu, siapkan perangkat memakai rate aktual.
   Aplikasi tanpa perangkat audio dapat berjalan tanpa mengambil puller.
3. Kirim input yang diizinkan dalam urutan kedatangan pada thread engine.
   Panggil `advance` sekali per tick dengan delta nanodetik dari host. Selama
   startup ikuti flag booting walaupun state Active. Tick terakhir boot tidak
   menjalankan frame tambahan. Saat menunggu atau anggaran habis kembalikan
   kontrol ke host. Hindari busy-loop dan pengulangan delta yang sama.
4. Jika belum pernah upload atau generation berbeda, ambil frame, konsumsi
   atau salin lalu lepaskan pinjaman sebelum memanggil engine lagi. Simpan
   generation **hanya setelah** presentasi berhasil. Saat kehilangan texture,
   lupakan generation lama atau kirim invalidate presentation.
5. Saat suspend, bedakan pembekuan emulasi dengan permintaan lifecycle MIDlet.
   Jika meminta pause AMS, beri kesempatan transisi berjalan sebelum membekukan.
   Hentikan perangkat, ekspor RMS yang sudah committed dan simpan secara atomik
   di host. Saat resume, reset acuan delta agar durasi suspend tidak masuk tanpa sengaja.
6. Untuk keluar normal, hentikan input baru, lanjutkan emulasi jika perlu,
   minta destroy MIDlet lalu jalankan tick sampai flag finished. Tangani penolakan
   destroy bersyarat dan batasi penantian di host. Lepas handle secara paksa
   tidak menjamin hook guest selesai. Simpan RMS terakhir yang tersedia.
7. Nonaktifkan callback, tunggu seluruh pull selesai, lepas puller, lepas engine,
   selesaikan penulisan blob dan lepas blob. Jalankan cleanup yang sama untuk
   kegagalan parsial. Jika engine lebih dulu dilepas, puller Rust yang masih
   hidup menghasilkan senyap. Tetap tunggu callback selesai sebelum melepas puller.

## 5. Batas keamanan yang perlu disetujui

Input guest dan file save dianggap tidak tepercaya. Pemanggil native bertanggung
jawab atas validitas memori dan sinkronisasi. Pemeriksaan NULL, alignment dan
panjang tidak membuktikan bahwa alamat masih hidup, alokasi cukup panjang,
handle bertipe benar atau tidak sedang dipakai thread lain. Jangan mengklaim
perlindungan terhadap pemanggil native berbahaya. Hindari registry handle global
dan mutex pada audio. Wrapper bahasa terkelola menyembunyikan pointer mentah
serta mewajibkan penutupan eksplisit.

**Pengecualian aturan yang diusulkan untuk SDK4B2.** Perbarui [AGENTS.md](../AGENTS.md)
dan pemeriksaan terkait hanya setelah persetujuan. Terapkan
`#![deny(unsafe_code, unsafe_op_in_unsafe_fn)]` pada adapter dengan opt-in
per item sekecil mungkin. Pertahankan `forbid(unsafe_code)` pada facade dan core.
Setiap blok memiliki komentar `// SAFETY:` yang menyebut bukti lokal dan kewajiban
caller. Audit semua ekspor termasuk atribut simbol, pembentukan slice, baca/tulis
field melalui pointer, transfer Box dan pelepasan. Tidak ada `unsafe impl Send/Sync`
untuk mengakali kepemilikan.

- Validasi seluruh argumen dan ruang output **sebelum** mutasi. Tolak NULL untuk
  data wajib, flag/action tak dikenal, panjang melampaui batas facade, overflow
  perkalian ukuran elemen dan alamat akhir yang membungkus. JAR wajib tidak kosong.
  JAD dan locale absen hanya dengan pasangan NULL dan panjang nol. Locale berupa
  UTF-8 valid tanpa NUL tertanam. JAR, JAD, RMS dan snapshot adalah byte mentah.
- Tiap rentang berada dalam satu alokasi hidup, selaras dan berukuran maksimal
  `isize::MAX` byte. Input terinisialisasi dan stabil. Output tidak overlap
  dengan input, handle, pinjaman atau output lain. Tangani panjang nol sebelum
  membuat slice dari pointer NULL. Tulis output mentah tanpa membaca memori
  yang belum diinisialisasi. Untuk PCM wajib gunakan buffer sampel terinisialisasi
  sebelum membentuk slice mutable. Ikuti kontrak Rust untuk
  [slice baca](https://doc.rust-lang.org/std/slice/fn.from_raw_parts.html) dan
  [slice mutable](https://doc.rust-lang.org/std/slice/fn.from_raw_parts_mut.html).
- Tidak ada reentrancy, exception C++, unwinding asing atau longjmp lintas ABI.
  Gunakan `extern "C"`. Pada build unwind, tangkap panic di dalam batas fungsi
  yang menjalankan Rust, sebelum kembali ke C. Tandai objek yang mungkin telah
  termutasi sebagai poisoned, izinkan hanya destroy. Saat create gagal jangan
  terbitkan handle. Jika pull panic, nolkan buffer valid dan hentikan stream.
  Jangan mencoba drop dua kali bila teardown gagal. Uji jalur panic lewat injeksi
  khusus test. Tidak memasang panic hook global milik aplikasi.
- [catch_unwind](https://doc.rust-lang.org/std/panic/fn.catch_unwind.html)
  hanya mencakup panic yang unwind. Abort, OOM fatal, pelanggaran kontrak pointer
  dan kegagalan ganda di destructor tidak memiliki jaminan recovery. Dokumentasikan
  strategi panic artefak sesuai [aturan FFI Rust](https://doc.rust-lang.org/nomicon/ffi.html#ffi-and-unwinding).
  Jangan membuka custom SF2 atau menonaktifkan validator demi ukuran binary.

## 6. Anggaran performa dan konsistensi data

### Presentasi

`frame` meminjam `cpu_frame()` tanpa readback GPU. Setiap baris berisi
`width` piksel dengan stride dalam piksel, urutan baris dari atas ke bawah,
`pixel_count = width × height`. Periksa dimensi dan panjang sebelum menerbitkan
pointer. Kata numerik `0xAARRGGBB` tersimpan sebagai byte B,G,R,A pada little-endian.
Uji merah dan biru secara terpisah. Gunakan swizzle shader atau buffer konversi
pakai ulang untuk API yang meminta RGBA. NO_FRAME tidak mengubah ukuran logis.

Generation 64-bit bisa wrap. Bandingkan dengan `!=` dan mulai ulang cache untuk
setiap engine baru. Jangan menyimpan pointer hanya karena generation sama.
Peminjaman menghindari salinan di batas C. Driver atau compositor masih dapat
menyalin data. Untuk render asinkron gunakan buffer host yang dipakai ulang dan
jangan menimpa slot yang masih dipakai GPU. Satu salinan frame 240 × 320 × 4
memindahkan 307.200 byte, sekitar 18,43 MB/s pada 60 frame per detik.

### Audio

`take_audio` memetakan `take_audio_puller()` satu kali per perangkat aktif.
Hanya `audio_pull` pada handle terpisah yang dapat berjalan paralel dengan
engine. Pull kedua yang bersamaan pada handle sama dilarang. Tidak ada jalur
konsumsi kedua lewat engine. Setelah destroy puller, host dapat mengambil lagi.

`capacity_frames` adalah jumlah frame stereo yang diminta. Satu frame berisi
dua sampel i16 native-endian, kiri lalu kanan. OK berarti seluruh buffer terisi
termasuk senyap bila mixer sibuk. Nol frame dengan NULL menjadi no-op untuk
handle valid. Periksa perkalian `frames × 2 × sizeof(int16_t)`. Saat status gagal,
host menyenyapkan keluaran dan meneruskan diagnosis ke thread kontrol.
Pada 48 kHz, 256 frame memerlukan 1.024 byte dan mewakili 5,33 ms audio.
Angka ini adalah jendela waktu perangkat, bukan pengukuran latensi Kilox.

Jalur normal pull tidak boleh mengalokasikan, memblokir, melakukan parsing,
memformat error, memanggil UI atau menyentuh JNI. Uji kontensi, pause, shutdown
dan pelepasan lease saat membuka ulang perangkat. Ukur distribusi waktu pull
dan jumlah underrun, jangan menyimpulkan kualitas audio dari status OK.

### Snapshot dan RMS

- `save_state` dan `export_rms` memindahkan hasil Vec dari facade ke blob
  immutable tanpa menyalin isinya lagi. `blob_view` meminjam pointer dan panjang
  byte. Batasi antrean save di frontend, misalnya satu penulisan aktif per sesi.
  Hindari dua panggilan serialisasi untuk ukur lalu isi saat guest bisa berubah.
  Bila save berkala terbukti mahal, ukur dahulu sebelum menambah API buffer reuse.
- Snapshot memakai payload engine KLOXST v4 yang berlaku sekarang. Jangan
  menambahkan prefix panjang atau padding milik transport Libretro. File yang
  dikelola RetroArch memerlukan verifikasi terpisah. Teruskan cek kompatibilitas
  facade meski nama file atau ekstensi cocok.
- Hentikan konsumsi audio dan kosongkan antrean PCM perangkat saat memulihkan.
  Penolakan restore oleh facade mempertahankan sesi. Setelah sukses, ambil
  `take_restore_audio_warning()` sekali dan proyeksikan ke flags tanpa membatalkan
  hasil. Buang cache frame, perbarui acuan waktu dan mulai kembali perangkat.
  Jangan mengulang restore karena warning audio.
- RMS menggunakan J2MREC yang terikat paket. Nama yang disarankan adalah
  digest paket dalam 64 digit hex kecil ditambah `.rms`. Impor hanya pada
  engine yang baru disiapkan tanpa backend terpasang. Tolak paket salah,
  data terpotong dan impor terlambat tanpa mengganti record. Host bertanggung
  jawab atas lokasi privat, penulisan temp lalu penggantian atomik, dan
  koordinasi dua sesi dengan digest sama. Snapshot dapat memuat data sensitif.

## 7. Integrasi per platform

| Konsumen | Jalur integrasi dan risiko utama | Bukti yang diperlukan |
| --- | --- | --- |
| C desktop | Header mandiri, library statis atau dinamis dan daftar kebutuhan linker tiap target. Satu jalur cleanup pada kegagalan. | Kompilasi dan tautkan di luar workspace. Jalankan dengan artefak yang dikemas. |
| C++ desktop | Bungkus handle dengan RAII move-only. Pastikan audio berhenti sebelum destructor dan jangan lempar exception ke Rust. | Uji keluar dini, perpindahan kepemilikan, buka ulang perangkat dan penghancuran berulang. |
| Kotlin / Android | Bridge kecil milik frontend dengan NDK [arm64-v8a](https://developer.android.com/ndk/guides/abis) dan Rust `aarch64-linux-android`. Tautkan statis ke bridge atau kemas library dinamis yang cocok. | Jalankan frontend terpisah. Uji kehilangan Surface, background, resume, audio, RMS dan reload. |
| Swift / iOS | Impor header C melalui modul host, kelola handle dengan owner eksplisit. Pisahkan artefak perangkat dan simulator. | Uji tautan serta lifecycle pada target sebenarnya sebelum mengklaim dukungan. |
| C# / Unity dan Flutter | Samakan calling convention, layout sequential, ukuran pointer dan `size_t`. Gunakan wrapper dispose dan antrean ke thread pemilik. | Cocokkan ukuran dan offset, uji GC saat native aktif, hindari pointer frame yang lolos ke UI asinkron. |
| Konsol dan Web | Kualifikasi toolchain konsol satu per satu. Browser mengikuti SDK5C melalui adapter WASM terpisah. | Tidak menyimpulkan dukungan kedua target dari keberhasilan C desktop. |

Di Android, letakkan engine di worker tetap. UI mengirim transisi input dan
lifecycle melalui antrean host. Worker memproses satu tick lalu mengunggah
piksel secara sinkron atau menyalin ke buffer presentasi yang tersedia.
Hindari satu panggilan JNI per piksel atau per sampel. Callback perangkat native
hanya memakai puller. Jangan menahan pin array Java sepanjang sesi. Host
menutup callback sebelum worker melepas handle. Catat versi NDK, API level,
arsitektur, fitur dan metode tautan untuk setiap hasil uji.

### Setelah MVP

Prioritaskan kebutuhan yang benar-benar muncul pada frontend pertama.
Untuk library manager, proyeksikan `KiloxPackage::inspect` tanpa boot. Untuk
LCDUI, simpan `ScreenRevision` di adapter dan beri token opaque bersama slot
agar command dari layar lama ditolak. Input teks memerlukan request ID,
batas UTF-16 guest, cancel terpisah dan perlindungan password. HostEvent
membutuhkan antrean terbatas serta kebijakan sinkron untuk kapabilitas dan
platform request. Jangan mengiklankan layanan yang tidak terpasang.
Profil tambahan, multitouch, GPU langsung, custom SF2 dan callback storage
masing-masing membutuhkan konsumen serta uji sendiri.

## 8. Rencana implementasi setelah persetujuan

| Urutan | Increment yang dapat di-commit | Bukti kelulusan |
| --- | --- | --- |
| SDK4B2.1 | Aturan unsafe yang disetujui, lisensi, crate, header, simbol versi dan create/destroy | Bandingkan sizeof, alignof, offsetof semua field dengan Rust per target. Uji major salah, minor terlalu baru, prefix pendek, ekor sentinel, JAR rusak dan error tanpa handle. |
| SDK4B2.2 | Tick, lifecycle, input, info dan frame | Jalankan fixture clean-room yang sama lewat Rust, C dan C++. Cocokkan urutan boot, input, ukuran logis, piksel, invalidasi, pause dan selesai. Uji kapasitas digest 31/32/33 dan sentinel. |
| SDK4B2.3 | Puller dan shutdown | Uji pengambilan ganda, callback bersamaan dengan advance, PCM kiri/kanan, jumlah byte, guard di ujung buffer, overflow, senyap, stop/join, buka ulang dan teardown. |
| SDK4B2.4 | Blob, RMS dan snapshot | Round-trip Rust ↔ C ↔ C++, blob tetap valid setelah engine dilepas, paket salah, restore ditolak, warning setelah commit, impor pre-boot dan reload lintas proses. |
| SDK4B2.5 | Paket uji mandiri dan pemeriksaan otomatis | C11 dan C++17 masing-masing static dan dynamic, default dan minimal. Periksa simbol ekspor, library yang benar-benar dimuat, kebocoran dan siklus create/destroy berulang. |
| SDK4B3 | Konsumen native Android ARM64 terpisah | Catat kompilasi, tautan dan eksekusi perangkat/emulator secara terpisah. Verifikasi piksel, kontrol, PCM dan keluaran perangkat, suspend/resume, kehilangan surface, RMS serta reload. |

**Metode audit.** Jalankan focused test sebelum setiap commit. Gunakan kasus
negatif yang memiliki kontrak terdefinisi, termasuk NULL, panjang nol, flag
asing, UTF-8 invalid dan ukuran overflow yang wajib ditolak sebelum dereferensi.
Jangan sengaja membaca frame kedaluwarsa atau melakukan double-free lewat alias.
Uji wrapper menolak akses lama dan pastikan frame diperoleh ulang. Pakai sanitizer
pada kombinasi toolchain yang mendukungnya, catat cakupan yang tidak tersedia.
Audit setiap blok unsafe beserta pasangannya di header. Jalankan
`python tools/verify.py --full` pada akhir tahap dan pastikan harness native
benar-benar dijalankan sebelum menyatakan SDK4B2 selesai.

**Metode ukur.** Bandingkan facade Rust dan pemanggil C pada build release,
fitur, JAR, input, delta, resolusi, sample rate dan mesin yang sama. Pisahkan
biaya startup, tick, presentasi, pull dan save. Laporkan p50/p95/p99, alokasi
adapter setelah pemanasan, peak memory saat save, underrun dan ukuran binary.
Target adapter adalah nol alokasi tambahan pada tick biasa, peminjaman frame dan
pull steady-state, tanpa salinan penuh untuk akses frame sinkron. Selidiki
setiap penyimpangan sebelum menjanjikan performa. Jangan menyatakan SDK Beta
atau kesiapan pasar dari keberhasilan verifikasi repositori saja.
