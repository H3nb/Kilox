# SDK5C — Proposal arsitektur kilox-wasm

**D1-D6 disetujui untuk SDK5C1-SDK5C6.** Publikasi dan perubahan kebijakan unsafe di luar lingkup. Kriteria induk ada di [execution plan](KILOX_AI_EXECUTION_PLAN.md).

## 1. Keputusan yang diminta

**Rekomendasi** — Satu `DedicatedWorker` per sesi aktif memiliki satu instans WASM dan satu `KiloxEngine`. Aplikasi mengimpor modul ES dengan deklarasi TypeScript. Worker memegang seluruh memori tamu. Thread utama mengelola DOM, izin, waktu presentasi dan perangkat audio. Mulai dari Canvas 2D dengan buffer RGBA yang bisa dipakai ulang dan AudioWorklet dengan blok PCM yang kepemilikannya dipindah. Simpan RMS di IndexedDB melalui adapter asinkron.

| Keputusan | Usulan untuk disetujui | Konsekuensi yang perlu diterima |
| --- | --- | --- |
| D1. Batas komponen | Tambah crate `kilox-wasm` MPL-2.0 yang bergantung langsung pada `kilox-ffi`. Logika browser berada di modul JS SDK. | Dua lapisan tipis untuk Rust dan JS. Kontrak web tidak bergantung pada ABI C atau layout internal VM. |
| D2. Dependensi | Satu dependensi Cargo eksternal langsung `wasm-bindgen` untuk target web, CLI yang versinya sama sebagai alat build, serta Playwright dan TypeScript untuk pengujian saja. | Perlu persetujuan eksplisit menurut [AGENTS.md](../AGENTS.md). Tanpa paket npm runtime, framework, CDN atau bundler wajib. |
| D3. Profil distribusi | `standard` memuat bank bawaan dan AAC. `minimal` tanpa keduanya. Rilis setiap profil hanya setelah diuji. | Standard memberi peluang MIDI terdengar sejak awal. Minimal memperkecil unduhan dengan mengorbankan fitur. SF2 kustom dinonaktifkan pada keduanya. |
| D4. Portabilitas | Baseline memakai Worker, Canvas 2D, pesan transfer dan audio opsional. | Ada penyalinan dari memori WASM. Tidak mensyaratkan isolasi lintas origin, SIMD, WebGL atau thread Rust. |
| D5. Data | RMS otomatis hanya bila diminta host. Snapshot manual. Storage gagal dilaporkan dan data yang sudah ada dilindungi. | Auto-save mempunyai jendela kehilangan data. Host dapat memilih mode tanpa penyimpanan atau membawa backend sendiri. |
| D6. Kualifikasi | Target awal Chromium dan Firefox desktop. WebKit sebagai pemeriksaan tambahan, Chrome Android dan Safari iOS dikualifikasi tersendiri. | Pengujian desktop tidak cukup untuk klaim perangkat mobile. Distribusi awal berupa ZIP lokal. |

Saran urutan persetujuan adalah D1–D6 untuk prototipe dan gate browser. Jaringan tamu, adapter GPU, memori bersama, distribusi npm, serta perubahan format snapshot tetap memerlukan keputusan tersendiri.

## 2. Bukti dari implementasi saat ini

- [Konfigurasi crate](../crates/kilox-ffi/Cargo.toml) menyediakan `aac`, `default-soundfont`, dan `workbench`. [Gate cross](../tools/verify.py) saat ini memeriksa `kilox-ffi --no-default-features` pada `wasm32-unknown-unknown`. Belum ada bukti pemuatan modul, audio, maupun persistensi browser.
- [Engine](../crates/kilox-ffi/src/engine.rs) memiliki `advance`, `is_booting` dan `is_finished`. Tick yang menyelesaikan startup tidak menjalankan frame ekstra. [Boot](../crates/kilox-ffi/src/engine/boot.rs) memiliki anggaran per hook. Jangan membuat loop boot tersendiri di JS.
- [Video](../crates/kilox-ffi/src/engine/video.rs) membedakan ukuran logis, piksel CPU opsional, readback eksplisit, invalidasi, dan generasi yang bisa berputar. [Audio](../crates/kilox-ffi/src/engine/audio.rs) menyediakan pull PCM, lease konsumen tunggal, serta pergantian perangkat.
- `rustc --print cfg --target wasm32-unknown-unknown` lokal melaporkan little-endian dan `panic="abort"`. [Impor SF2 eksternal](../crates/kilox-audio/src/lib.rs) ditolak pada konfigurasi ini. [Bank bawaan](../crates/kilox-audio/src/default_soundfont.rs) mempunyai jalur terpisah. Uji sintesis dan PCM aktual sebelum menyatakan MIDI didukung.
- [Batas frontend](../crates/kilox-midp/src/session/midlet_types.rs) mencapai JAR 64 MiB dan ekspansi 256 MiB. Salinan di JS, staging, heap tamu, decoder, GPU dan snapshot bisa hidup bersamaan. Membawa batas tersebut langsung ke browser mobile berisiko.
- [Cargo.lock](../Cargo.lock) sudah mencatat `wasm-bindgen 0.2.130`, `js-sys 0.3.107` dan `web-sys 0.3.107`. Pemeriksaan `cargo tree --locked -p kilox-ffi --target wasm32-unknown-unknown --no-default-features -e normal` tidak menunjukkan ketiganya pada graf minimal. Status transitif di lockfile tidak memberi izin dependensi langsung. CLI belum ditemukan di PATH saat audit.

## 3. Batas komponen dan alternatif

```text
Aplikasi web / framework
    │ API ES module + .d.ts
    ▼
Main thread   canvas, input, AudioContext, izin, lifecycle, storage adapter
    │ MessageChannel kontrol + transfer buffer frame / RMS / snapshot
    ▼
DedicatedWorker   antrean serial, binding privat, pacing, konversi RGBA
    │ wasm-bindgen                         │ port PCM dan pengembalian blok
    ▼                                      ▼
kilox-wasm → kilox-ffi → core           AudioWorkletProcessor → speaker
              satu engine                  hanya konsumsi PCM
```

| Alternatif | Pertimbangan |
| --- | --- |
| C ABI v1.1 lewat Emscripten | Dapat memakai header C, tetapi memerlukan pengelolaan pointer, alokasi dan handle lintas JS. Struktur ABI native tidak memberi manfaat pada DOM, Worklet atau IndexedDB. Gunakan C ABI sebagai referensi perilaku. |
| Ekspor WASM manual | Mengurangi alat build, tetapi memerlukan protokol alokasi, string, error dan ownership buatan sendiri. Risiko penyimpangan tinggi. |
| `wasm-bindgen --target web` + JS tipis | Pilihan utama. Glue ES module dapat dimuat langsung. JS mengelola API browser tanpa mengharuskan Rust memegang objek DOM. [Panduan deployment](https://wasm-bindgen.github.io/wasm-bindgen/reference/deployment.html). |
| Engine di thread utama | Mudah dicoba, tetapi validasi paket, kompilasi kelas dan tick panjang dapat memblokir input. Jika Worker tidak tersedia, gagal dengan alasan eksplisit. |
| Engine di AudioWorklet atau shared WASM threads | Mengikat kerja VM pada deadline audio dan menambah kebutuhan sinkronisasi. Hindari pada baseline. |

### Pembagian file yang diusulkan

| Lokasi | Tanggung jawab |
| --- | --- |
| `crates/kilox-wasm/src/lib.rs`, `session.rs` | Ekspor privat, validasi, lifecycle, konversi status dan kepemilikan engine |
| `video.rs`, `audio.rs`, `ui.rs`, `storage.rs` dalam crate tersebut | Buffer dan konversi tipe, handle revisi lokal, pemetaan event dan byte persisten sesuai kebutuhan |
| `crates/kilox-wasm/web/index.js` dan `index.d.ts` | API publik, validasi opsi, error bertipe, kontrol Worker dan pelepasan sumber daya |
| `web/worker.js`, `present.js`, `audio-worklet.js`, `storage.js` | Pacing dan pesan, presentasi, konsumen audio, transaksi IndexedDB |
| `examples/web-sdk/` | Contoh statis dengan pemilih JAR lokal, keypad, editor, aktivasi audio, ekspor data dan penghentian sesi |
| `tools/build_web_sdk.py`, `tools/test_web_sdk.py` | Build reproducible dari lockfile, staging lokal, server loopback dan pemanggilan tes browser |

Pisahkan file ketika tanggung jawabnya sudah nyata. JS dan deklarasi SDK mengikuti lisensi komponen SDK. Usulkan MIT untuk contoh mandiri mengikuti contoh native dan GPL-3.0-only untuk alat internal. Periksa [kebijakan lisensi](licensing.md), header SPDX, aset, kode glue dan notices sebelum commit implementasi. Jangan impor kode Desktop, JNI, Libretro atau `kilox-cabi`.

## 4. Kontrak untuk pengembang frontend

Satu jalur utama untuk aplikasi. Tidak ada kebutuhan memanggil fungsi WASM mentah, meneruskan pointer atau menjalankan loop VM sendiri. Contoh berikut merupakan rancangan, belum dapat dieksekusi.

```js
import { createKilox } from "./kilox/index.js"

const sdk = await createKilox({ variant: "standard" })
const suite = await sdk.inspect({ jar: file })
const player = await sdk.prepare({
  jar: file, midlet: suite.entries[0].number,
  profile: "generic", width: 240, height: 320,
  canvas: document.querySelector("canvas"),
  storage: { mode: "indexeddb", namespace: "my-app", slot: "main" }
})
const off = player.onEvent(event => handleKiloxEvent(event))

playButton.onclick = async () => {
  await player.enableAudio().catch(showMutedReason)
  await player.start()
}
pauseButton.onclick = () => player.pause()
resumeButton.onclick = () => player.resume()
stopButton.onclick = async () => {
  await player.close()
  off()
}
```

Pola konsumsi untuk frontend yang mengelola penyimpanan sendiri memakai `storage: { mode: "memory" }`. Untuk memasukkan RMS sebelum boot, baca byte dari backend aplikasi lalu berikan `rms` saat prepare. Aplikasi bertanggung jawab menyimpan hasil `exportRms()`. Untuk IndexedDB internal gunakan namespace stabil milik aplikasi. Pisahkan namespace bila beberapa pengguna berbagi browser. Pada jalur pemilih file, buat object URL hanya untuk gambar yang sudah diperiksa dan cabut setelah dipakai.

Program produksi perlu menangani penolakan Promise, konflik penyimpanan dan pembatalan navigasi. Aktifkan audio langsung dari gesture. `enableAudio` harus membuat atau melanjutkan konteks sebelum `await` pertama. Lihat [kebijakan autoplay](https://developer.mozilla.org/en-US/docs/Web/Media/Guides/Autoplay).

| API publik usulan | Semantik |
| --- | --- |
| `createKilox(options)` | Resolusi aset relatif terhadap `import.meta.url`, varian eksplisit, URL lokal bisa ditimpa host tepercaya. Jangan mengakses DOM saat modul diimpor untuk mendukung SSR. |
| `sdk.inspect({jar,jad?})` | Metadata, digest heksadesimal, daftar MIDlet bernomor mulai 1 melalui `KiloxPackage` tanpa boot. Worker sementara untuk inspeksi mandiri, selalu dihentikan. Batasi konkurensi impor library. |
| `sdk.readIcon({jar,jad?,midlet,maxBytes})` | Ikon terenkode opsional. Verifikasi identitas bila memakai hasil inspeksi sebelumnya. Batasi byte dan dimensi decode. Jangan injeksikan konten sebagai markup. |
| `sdk.prepare(options)` | Satu engine baru. JAR wajib, JAD opsional, MIDlet 1 secara default, kelima profil sesuai SDK native. Tentukan dimensi logis, locale, epoch awal dan kemampuan sebelum tick pertama. Bisa langsung dipakai tanpa `inspect`. |
| `player.start() / pause() / resume()` | Mengatur loop host. Pause membekukan waktu virtual. Permintaan AMS dipisah lewat `requestMidlet(action)` untuk pause, start dan destroy. |
| `player.key(code, action) / pointer(id,x,y,action)` | Kirim kode MIDP dan koordinat logis. Fungsi sinkron mengembalikan status diterima antrean lokal. Penolakan core dilaporkan dengan nomor urut. |
| `player.ui() / activate(revision,slot)` | Judul, jenis layar, label, tipe, prioritas dan field saat diminta. Slot mulai 0. Tolak revisi kedaluwarsa. |
| `openText(revision,slot) / submitText(id,value)` | `null` membatalkan, string kosong mengosongkan. Hormati maksimum unit UTF-16 dan constraints. Gunakan `HostEvent` sebagai sumber status buka/tutup. |
| `enableAudio() / disableAudio()` | Aktivasi terpisah dari boot. Laporkan sample rate aktual, mode mute dan kegagalan. |
| `saveState() / loadState(bytes)` | `Uint8Array` milik host. Restore sukses dapat membawa peringatan audio yang terpisah. |
| `exportRms() / flushStorage()` | Ekspor record committed. Flush selesai setelah penyimpanan benar-benar mengonfirmasi transaksi. Impor eksplisit hanya pada `prepare({rms})` dengan storage otomatis nonaktif. |
| `capabilities / onEvent(listener) / close()` | Laporkan kemampuan aktual dan perubahan mode. Listener mengembalikan unsubscribe. Close idempoten, menunggu cleanup dan flush dengan batas waktu. `terminate()` untuk penghentian paksa dengan risiko kehilangan data. |

Byte input menerima `File`, `Blob` atau `Uint8Array`. Utamakan File/Blob ke Worker dan periksa ukuran sebelum `arrayBuffer()`. Untuk typed array salin hanya rentang yang terlihat sehingga buffer asli host tetap utuh. Tolak buffer terlepas atau berbagi memori pada baseline. Hasil dan pesan yang dikirim keluar selalu milik penerima. [Aturan transfer ArrayBuffer](https://developer.mozilla.org/en-US/docs/Web/API/Web_Workers_API/Transferable_objects).

**Batas integrasi** — React, Vue dan Svelte membuat sesi setelah mount dan memanggil close saat unmount. Pakai token pembatalan agar hasil prepare terlambat tidak menghidupkan sesi lama. Pertahankan listener dan frame di luar render state framework. SDK tidak mengambil alih keyboard global, fullscreen, navigation atau desain kontrol. Framework wrapper terpisah ditunda sampai ada konsumen nyata.

## 5. Protokol Worker, lifecycle dan input

**Kepemilikan dan pembatalan** — Sediakan `AbortSignal` saat inspect dan prepare. Bila dibatalkan, lepaskan file, channel, antrean dan Worker sementara. Jika JS sedang menunggu fungsi WASM sinkron, hentikan Worker dari luar. Pesan yang masuk ketika menunggu storage atau audio tidak boleh memicu mutasi reentrant. Jangan menggantungkan thread utama pada lock Worker.

**State host** — `preparing → ready → running ⇄ paused → closing → closed`. Setiap state aktif dapat berakhir di `failed`. Simpan flag `booting`, `finished` dan status AMS secara terpisah dari state host. `start()` mengakui loop aktif. Event `readyToPlay` muncul satu kali setelah startup selesai bila sesi masih hidup. Jangan menahan Promise sampai guest yang sedang menunggu input selesai.

- Lakukan handshake versi protokol privat dan ID build sebelum mengirim JAR. Glue, Worker, Worklet, deklarasi dan WASM harus berasal dari build sama. Tolak kombinasi cache lama dengan `assetMismatch`. Jangan menambah nomor versi snapshot atau ABI C.
- Pesan kontrol membawa `sessionId, epoch, seq, op, payload`. Satu dispatcher mengurutkan seluruh mutasi. Cocokkan balasan dengan permintaan, tolak operasi ilegal, batalkan Promise lama ketika close, trap atau restore sukses. Gunakan ID string untuk u64 yang melintasi API publik. Jangan memotong nilai ke `Number` secara diam-diam.
- Hanya satu tick sedang diproses. Thread utama menggabungkan callback `requestAnimationFrame` yang tertinggal menjadi timestamp terbaru. Hitung delta dari timestamp terakhir yang diterima, simpan pecahan saat mengubah ke nanodetik. Batas awal 100 ms per tick interaktif, catat waktu yang dibuang. Mode tes memakai delta eksplisit tanpa clamp. Clock wall awal disuntikkan sekali. Waktu audio dan jumlah frame yang tampil tidak mengubah waktu tamu.
- Batasi budget boot dan frame lewat API engine. Jalankan `advance(dt)` sekali, periksa status, drain event, tarik PCM dan publikasikan video bila tersedia. `BudgetExhausted` menyerahkan kendali ke event loop. Jangan menambahkan waktu yang sama dua kali. Sediakan tes startup menunggu, overload dan cleanup setelah state destroyed.
- Pada `visibilitychange` tersembunyi, lepaskan tombol dan pointer, pause otomatis, kosongkan audio dan coba flush RMS. Saat kembali, reset basis waktu dan lanjutkan hanya bila pause disebabkan SDK. Pause host eksplisit selalu dihormati. Perlakukan penutupan halaman sebagai best effort.
- Antrean input awal 256 item. Gabungkan drag berurutan untuk ID sama dan coalesce tick, jangan melewati penghalang urutan. Pertahankan press/release, cancel dan kontrol. Bila kapasitas habis, tolak input baru secara terlihat dan jalankan reset input berprioritas dengan pelepasan semua tombol aktif. Uji fokus hilang dan `pointercancel`.
- Balikkan transformasi CSS, letterbox dan rotasi sebelum mengirim koordinat. Petakan pointer utama ke 0, ID tambahan stabil selama kontak hanya pada Nokia Touch. Profil tanpa pointer melaporkan batasnya. Tahan revisi asli `UiSnapshot` dan target `TextInput` di Worker, satu snapshot UI terakhir. Jangan mengekspos objek heap. Ikat ID ke sesi dan epoch, validasi lagi melalui engine.
- `HostEvent` dikuras setiap tick termasuk startup dan sesudah perintah yang bisa menghasilkan event tanpa tick. Pertahankan urutan, batas dan notifikasi overflow [antrean inti](../crates/kilox-ffi/src/engine/events.rs). Batasi pula backlog Worker→host dengan ACK dan hentikan pemberian tick saat host tertinggal. Jangan membuang pembatalan editor atau restore.
- Default tolak platform request, clipboard, haptics, lampu, HTTP, socket dan akses filesystem OS. Preview pertama mendukung editor dan pemberitahuan internal. Untuk efek opt-in di masa depan, wajib ada kemampuan nyata dan kebijakan sinkron yang sesuai. Jangan menganggap izin browser yang belum diputuskan sebagai sukses. Simpan tiket deferred dalam Worker. Pembukaan URL membutuhkan validasi dan persetujuan terpisah dari guest.

## 6. Video dan kepemilikan memori

**Jalur baseline** — Worker membaca `logical_size()` dan `frame_generation()`. Panggil `cpu_frame()` tanpa readback implisit. Jika tidak tersedia, pertahankan frame lalu dan dimensi logis. Hanya tandai generasi sudah dikirim setelah transfer sukses. Bila buffer sibuk, ingat bahwa frame terbaru belum disajikan. Paksa refresh pada startup, restore, perubahan ukuran, reset canvas dan kembalinya tab.

1. Validasi perkalian `width × height × 4` dengan aritmetika terperiksa. Pixel engine `0xAARRGGBB` berada sebagai byte `BB GG RR AA` pada target ini. Tulis RGBA eksplisit ke scratch Rust persisten. Merah opak menjadi `FF 00 00 FF`. Uji alpha sebelum komposit. [Format ImageData](https://developer.mozilla.org/en-US/docs/Web/API/ImageData/data).
2. Adapter privat dapat mengembalikan offset dan panjang scratch miliknya dengan `as_ptr()` tanpa dereference mentah di Rust. JS privat membaca `memory.buffer` sesudah seluruh panggilan WASM yang berpotensi mengalokasikan. Validasi `offset ≤ byteLength` dan `len ≤ byteLength - offset`. Tidak boleh ada panggilan WASM lain atau `await` antara pengambilan view dan pemakaian.
3. View privat berlaku hanya untuk salinan sinkron tersebut. Bila di-cache, cek identitas buffer, offset, panjang serta invalidasi setiap akses. `memory.grow(0)` pun bisa melepaskan view lama pada memori non-shared. Buffer scratch juga bisa berpindah tanpa memory growth. Berlaku pula bagi audio, ikon dan ekspor state. [Semantik Memory.grow](https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/Memory/grow).
4. Salin ke satu dari dua ArrayBuffer JS yang sedang bebas. Transfer dengan `postMessage`. Thread utama membentuk `Uint8ClampedArray` dan `ImageData`, menjalankan `putImageData` lalu mengembalikan buffer. Alokasi wrapper JS tetap mungkin. Jangan transfer `WebAssembly.Memory.buffer` atau mengekspos view mentah pada aplikasi.
5. Pisahkan ukuran backing canvas logis dari ukuran CSS. Skala piksel sesuai preferensi host. Frame lama yang sedang transit diperiksa epoch dan ukuran sebelum tampil. Kembalikan buffer meski frame dibuang. Jika kedua buffer habis, lewati konversi sampai tersedia kredit.

**Alternatif yang layak diukur** — [OffscreenCanvas](https://developer.mozilla.org/en-US/docs/Web/API/HTMLCanvasElement/transferControlToOffscreen) dapat menghapus pengiriman piksel antar-thread. Uji dukungan konteks sebelum memindahkan canvas aplikasi. Siapkan penggantian elemen bila Worker mati setelah transfer. Shader WebGL2 dapat menukar kanal saat sampling dengan upload BGRA sebagai RGBA, tetapi menambah penanganan context loss, orientasi dan alpha. Tunda keduanya sampai baseline terukur.

**Biaya minimum teoretis** — Pada 240×320 satu frame RGBA berukuran 307.200 byte. Pada 60 frame berubah per detik satu penyalinan penuh memindahkan 18,432 MB/s. Tiga buffer tambahan memerlukan 921.600 byte. Pada 480×640 angka tersebut menjadi empat kali lipat. Ini belum menghitung pembacaan sumber, konversi, kompositor atau overhead browser.

## 7. Audio yang tidak memblokir VM

[AudioWorklet](https://developer.mozilla.org/en-US/docs/Web/API/AudioWorklet) memerlukan secure context. Buat `AudioContext` melalui interaksi pengguna. Hubungkan port Worker dan processor sekali lewat `MessageChannel`. Core tetap berada di Worker. Worklet hanya mengonsumsi PCM, tanpa boot WASM, parsing, mutex, `Atomics.wait`, fetch, log atau pembuatan buffer di `process()`.

- Gunakan sample rate aktual konteks. Bila berbeda dari konfigurasi awal, hentikan dan lepaskan lease sebelumnya, lalu `open_audio_device(rate, bank)` dengan pilihan bank yang sama. Bila sama ambil `take_audio_puller()` satu kali. Jangan memakai `pull_audio_pcm` secara paralel. Simpan bank bawaan yang sudah disiapkan di sisi Rust. Gagal membuka perangkat berarti status audio perlu diperbarui, bukan alasan mengulang boot.
- Gunakan `render_interleaved_f32` dengan dua kanal dan scratch tetap. Worker menyalin PCM ke pool awal delapan blok, masing-masing 512 frame stereo f32. Total payload pool 32 KiB. Transfer kepemilikan, simpan view saat pesan tiba, pisahkan kanal ke array output browser dalam callback. Baca jumlah frame aktual dari output [setiap process](https://developer.mozilla.org/en-US/docs/Web/API/AudioWorkletProcessor/process). Tangani quantum yang melintasi dua blok dan channel mono.
- Mulai dari prefill tiga blok, refill saat tersisa dua dan berhenti saat empat. Pada 48 kHz tiga blok setara 32 ms antrean sebelum latensi perangkat. Ini hipotesis tuning. Kembalikan kredit dan blok bekas secara terbatas lewat port. Jangan membuat pesan per sampel. Hindari membuat objek baru di callback. Transfer message sendiri dapat memicu biaya runtime, jadi ukur jitter.
- Tarik saat tick atau permintaan refill terjadwal pada owner yang sama. Tetapkan batas kerja per giliran. Jangan memajukan VM karena Worklet meminta data. Batasi produksi terhadap waktu virtual dan prefill. Ukur drift dengan nada dan transisi start/stop. Cegah blok diam yang dirender terlalu jauh ke depan menunda suara.
- Saat underrun isi sisa output dengan nol, laporkan jumlah frame hilang dan isi ulang bertahap. Saat antrean penuh, hentikan produksi. Jangan menambah buffer tanpa batas. Reset epoch audio dan buang blok lama saat pause, seek/restore, perubahan device atau penutupan. ACK flush sebelum melanjutkan suara. Blok dalam pipeline perangkat mungkin sudah tak dapat ditarik kembali.
- Jika worklet diblokir, autoplay ditolak atau perangkat hilang, lanjutkan dengan indikator `muted` dan opsi retry. Saat mute panjang, pastikan guest tetap mendapat sink yang sesuai bila diperlukan untuk kemajuan MIDI dan pelaporan kegagalan. Uji guest selesai bermain audio tanpa perangkat. Bedakan kemampuan decode, bank terpilih dan perangkat yang benar-benar mengonsumsi sampel.
- Tahap berikutnya dapat mengukur ring buffer `SharedArrayBuffer` khusus PCM jika transport pesan terbukti menjadi kendala. [Memori bersama](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/SharedArrayBuffer) memerlukan secure context dan isolasi lintas origin. Jangan mewajibkan COOP/COEP pada baseline. Jika kelak dipakai, uji integrasi iframe dan aset pihak ketiga serta pertahankan fallback transfer.

## 8. Persistensi, restore dan kegagalan

**Pisahkan dua jenis data.** Gunakan byte RMS dari `export_rms_bytes()` dan byte snapshot `KLOXST` engine dari `save_state()`. Jangan menyalin pembungkus RetroArch atau menambah format guest. Simpan metadata host pada record IndexedDB terpisah dari byte portabel. Jangan mengandalkan nama file sebagai identitas.

| Operasi | Protokol |
| --- | --- |
| Prepare | Worker memanggil prepare, membaca digest engine, mengirim status menunggu storage. Host membaca key `[namespace, digest, slot, "rms"]` dan revisi. Worker mengimpor hanya ke engine baru tanpa RecordStorage sebelum boot, pause atau restore. Start baru diizinkan setelah ACK. |
| Data tidak ditemukan | Mulai dengan record kosong. Bedakan dari pembacaan gagal, data rusak atau digest tak cocok. Kegagalan tidak boleh memicu penimpaan otomatis dengan data kosong. Sediakan retry, unduh salinan dan mode sementara. |
| Auto-save | Engine saat ini tidak mengekspos generasi RMS. Usulkan satu ekspor setiap 5 detik saat aktif, juga pada pause, exit, close dan flush eksplisit. Bandingkan byte committed dengan salinan terakhir bila biaya layak. Ukur pada RMS besar. Jangan polling tiap frame. |
| Commit | Satu write sedang berlangsung per slot. Gabungkan permintaan berikutnya, simpan urutan dan epoch. Dalam satu transaksi readwrite bandingkan revisi terakhir, tulis bytes dan revisi baru. Konflik tab lain menghentikan autosave, tawarkan ekspor dan penyelesaian eksplisit. Hanya [transaction complete](https://developer.mozilla.org/en-US/docs/Web/API/IDBTransaction/complete_event) yang mengakui commit. |
| Save state | Simpan per slot eksplisit, terpisah dari auto-save RMS. Sertakan digest, profil, ukuran, identitas build dan schema sebagai metadata UX. Validasi final tetap milik core. Jangan klaim dukungan silang CPU atau versi sebelum diuji. |
| Restore | Serialkan dengan input dan write. Selesaikan write sebelumnya, hentikan tick, tahan presentasi dan audio. Bila validasi gagal, lanjutkan state lama tanpa mengganti epoch sesi. Bila sukses, naikkan epoch, buang view, prompt dan latch lama, panggil `take_restore_audio_warning()`, minta frame baru dan isi ulang audio. Sampaikan warning terpisah dari hasil restore. |
| RMS setelah rewind | Restore dapat mengembalikan record lebih lama. Hentikan auto-save ke slot asli sampai host memilih mengganti data atau membuat cabang slot. Beri tahu host sebelum close. Snapshot yang diimpor tidak boleh diam-diam menimpa save terbaru. |
| Gangguan storage | Tangani quota, mode privat, DB diblokir, abort, migrasi schema host dan konflik revisi. Tandai `unsaved` dan pertahankan kemampuan ekspor. Jangan menjanjikan last-minute flush. [Retensi dan eviction](https://developer.mozilla.org/en-US/docs/Web/API/Storage_API/Storage_quotas_and_eviction_criteria) bergantung pada kebijakan browser. |

`close()` menghentikan input, meminta destroy, memberi tick cleanup terbatas sampai `is_finished()`, mengambil RMS terakhir, menunggu transaksi, lalu melepas audio, port, binding, URL objek dan Worker. Bila flush gagal, kembalikan error dengan jalur retry atau ekspor sebelum pelepasan final. `terminate()` membatalkan antrean dan mengabaikan respons terlambat. Jangan pernah menggunakan Worker yang sudah trap untuk memperoleh data penyelamatan.

## 9. Keamanan, sumber daya dan model error

**Batas kepercayaan** — JAR, JAD, ikon, snapshot, RMS, judul, label dan URL tamu tidak tepercaya. Aplikasi, origin, adapter, glue dan distribusi WASM berada di sisi tepercaya. Worker mengisolasi penjadwalan dan memudahkan pemulihan trap. Worker tetap memiliki otoritas origin melalui JS host. Aplikasi berisiko tinggi dapat menempatkan player pada origin khusus dengan protokol host terbatas.

| Risiko | Kendali dan tes negatif |
| --- | --- |
| Input terkompresi atau alokasi berlebih | Usulan awal mengikuti `ArchiveLimits::default()` untuk JAR 16 MiB, entri 16 MiB, ekspansi 64 MiB dan 4.096 entri. Terapkan batas yang sama pada inspect dan prepare. Cek ukuran sebelum transfer dan sebelum binding menyalin data. Batasi juga JAD, ikon, jumlah piksel, heap, RMS, snapshot, event dan teks. |
| Kehabisan memori WASM | Mulai pengujian dengan maksimum 1.048.576 piksel logis, ikon 512 KiB, JAD 64 KiB, RMS 8 MiB dan snapshot 64 MiB. Pilih batas terendah antara adapter, format dan core. Ukur peak gabungan JS/WASM termasuk ekspor ulang. Tetapkan batas memori linker setelah pengukuran. Tolak ukuran yang melebihi batas sebelum menggandakan buffer. Pertahankan akses ke salinan asli milik host bila impor ditolak. |
| Loop berat atau trap | Budget per tick, antrean terbatas, watchdog terpisah pada main thread saat operasi aktif. Awal 10 detik tanpa kemajuan, lebih longgar saat prepare dan tanpa menghitung tab tersuspensi. Sediakan penghentian manual. Setelah `WebAssembly.RuntimeError` atau Worker gagal, tandai failed, putus audio dan invalidasi seluruh handle. Buat Worker baru, muat commit baik terakhir dengan izin host. |
| Injeksi dan kebocoran | Render label sebagai teks, tanpa `innerHTML`, eval, impor modul dari guest atau handler URL otomatis. Tolak path aset yang dikendalikan tamu. Jangan log byte, password, URL lengkap, clipboard, stack atau state dump. Snapshot dan RMS dapat berisi data pribadi meskipun event tidak memuat password. Ekspor harus atas permintaan pengguna. |
| Izin dan origin | HTTPS untuk produksi, MIME `application/wasm` dan JS module benar, Worker dan Worklet dari origin tepercaya. Batasi `worker-src`, `script-src` dan `connect-src`. Uji [kebijakan CSP untuk WASM](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/script-src) dengan `'wasm-unsafe-eval'` bila diperlukan. Hindari `'unsafe-eval'` luas, inline script serta Worker dari blob secara default. |
| Aset kedaluwarsa | Direktori build immutable, manifest satu revisi, nama ber-hash, pembaruan atomik dan tes cache campur. Checksum membantu deteksi kerusakan. Kepercayaan distribusi tetap memerlukan origin dan proses rilis tepercaya. |

Bedakan ukuran berkas RMS dan kuota guest. [RecordLimits::large](../crates/kilox-midp/src/profile/records/limits.rs) membatasi total payload 4 MiB dan setiap record 512 KiB. Angka 8 MiB di atas membatasi berkas masuk termasuk metadata. Record yang lolos batas berkas masih bisa ditolak decoder. Untuk ekspor yang melampaui kapasitas, laporkan error tanpa menghapus salinan lama.

Batas di atas merupakan kebijakan web awal untuk divalidasi pada fixture dan perangkat. Ukuran wire RMS mencakup metadata. Pastikan batas payload, overhead dan format ekspor konsisten saat menguji kasus maksimum. Jangan mengubah default core lintas platform.

**Error publik** — `KiloxWebError { code, operation, kind?, message, stateCommitted?, retryable? }`. `kind` mengikuti [ErrorKind dan diagnostic](../crates/kilox-ffi/src/error.rs) untuk kegagalan core. Kode host mencakup `unsupported`, `assetMismatch`, `invalidInput`, `invalidState`, `storageConflict`, `quota`, `permissionDenied`, `timeout`, `workerLost` dan `closed`. Retry ditentukan per operasi. Jangan mengulang otomatis tick, aktivasi command atau restore setelah hasil tidak diketahui. UI boleh menerjemahkan kode. Hindari parsing teks error atau mengirim `Debug` Rust.

## 10. Dependensi dan build

| Komponen | Keputusan | Validasi sebelum diterima |
| --- | --- | --- |
| `kilox-ffi` | Path dependency, `default-features = false`, forward `aac` dan `default-soundfont` secara eksplisit. | Tidak membawa `workbench`, filesystem host, WGPU atau C ABI. Bangun varian secara terisolasi. |
| `wasm-bindgen` | Satu crate eksternal langsung yang diusulkan untuk `wasm32-unknown-unknown`. Mulai dari versi terkunci yang cocok. Gunakan parameter skalar, string dan byte pada boundary privat. | Verifikasi CLI pasangan tersedia, kompatibel dengan Rust workspace, output ES module, lisensi transitif, impor WASM dan generated glue. Jangan mengubah lockfile di tahap proposal. |
| `wasm-bindgen-cli` | Alat build terpin, `--target web`. Hindari `wasm-pack` pada baseline. | Catat versi pada manifest. Gagal jelas saat versi tidak cocok. Jangan masukkan CLI di runtime. |
| `js-sys`, `web-sys`, `serde-wasm-bindgen`, `wasm-bindgen-futures` | Tidak diusulkan sebagai dependensi langsung. Semua API browser dan Promise dikelola JS. | Ukur biaya serialisasi metadata. Jika binding privat perlu dependensi tambahan, dokumentasikan dan minta persetujuan. |
| Playwright dan TypeScript | Usulan dev-only, paket dan browser terpin dengan lock terpisah di direktori tes, tanpa dependensi npm bagi konsumen. | Uji Chromium dan Firefox di CI. Verifikasi lisensi alat dan proses instalasi binary browser. Jangan membundel browser. Alternatif tanpa npm runtime tetap dapat diuji manual, tetapi bukti manual saja kurang untuk gate regresi. |
| `wasm-opt`, SIMD, threads, compression khusus | Tunda optimisasi opsional sampai ada baseline dan pengukuran diferensial. | Izinkan kompresi HTTP standar pada host. Catat ukuran mentah dan terkompresi. |

**Kontrak build yang diusulkan** — Gunakan `crate-type = ["cdylib", "rlib"]` dengan binding khusus target wasm32 dan fungsi konversi murni yang bisa diuji secara native. Contoh perintah berikut baru berlaku setelah persetujuan dan pembuatan crate. Pisahkan direktori target per varian atau salin hasil sebelum build berikutnya.

```sh
cargo build --locked --profile dist --target wasm32-unknown-unknown -p kilox-wasm --no-default-features --features aac,default-soundfont
wasm-bindgen --target web --typescript --out-dir target/web/standard/private target/wasm32-unknown-unknown/dist/kilox_wasm.wasm
cargo build --locked --profile dist --target wasm32-unknown-unknown -p kilox-wasm --no-default-features
wasm-bindgen --target web --typescript --out-dir target/web/minimal/private target/wasm32-unknown-unknown/dist/kilox_wasm.wasm
```

Validasi deklarasi privat hasil generator terhadap facade JS. Periksa deklarasi publik dengan fixture TypeScript pada compiler terpin sebagai alat tes tambahan, tanpa memasukkannya ke aplikasi pengguna. Usulkan Playwright dan TypeScript dalam satu lingkungan dev-only. Pastikan setiap build memeriksa graf fitur efektif dan mendeteksi kebocoran bank atau AAC ke minimal.

Pertahankan `#![forbid(unsafe_code)]` pada adapter dan core. Verifikasi interaksi macro binding dengan lint melalui prototipe kecil. Jangan memperluas pengecualian C ABI ke WASM. Audit glue yang dihasilkan dan bedakan dari jaminan safety Rust. Jangan menyimpan referensi `JsValue`, DOM atau callback JS di engine. Penuhi aturan tipe publik milik Rust `Send + 'static`, pisahkan objek JS privat. Uji kegagalan pemuatan jika import tidak tersedia, jangan memasang polyfill yang berpura-pura sukses.

Artefak lokal per varian mencakup `index.js`, `index.d.ts`, Worker, Worklet, glue privat, `.wasm`, manifest build/fitur/checksum, lisensi, notices, akses sumber dan contoh HTML. Sediakan petunjuk hosting subpath dengan URL relatif. Uji HTTP biasa pada localhost dan HTTPS produksi, header CSP ketat dan cache lama. Jangan mengandalkan `file://`. Tidak ada publish, push atau upload JAR.

## 11. Pengukuran dan acceptance criteria

Jalankan pada build release yang identik dengan distribusi. Gunakan fixture clean-room dengan hash, browser dan versi OS tercatat, mode daya tetap, ukuran layar, sample rate, revisi dan varian tercatat. Pisahkan startup dingin, cache hangat, steady state, suspend dan restore. Laporkan angka absolut serta perbandingan hanya untuk skenario sebanding.

| Area | Kriteria lulus yang dapat diamati |
| --- | --- |
| Build dan integrasi | Dua varian dimuat dari ZIP hasil ekstraksi pada origin tanpa COOP/COEP. Halaman ES module tanpa bundler dan satu konsumen TypeScript menggunakan API publik saja. Uji subpath, CSP, MIME salah, cache campur, Worker hilang, izin audio ditolak, dan close berulang. |
| Paket dan lifecycle | Periksa metadata sebelum boot. Gunakan `embedding-budget-48_0.jar` untuk budget kecil, startup tertunda dan fault. Pastikan worker UI tetap responsif, tick tidak ganda, pause tidak memajukan virtual clock, cleanup selesai atau timeout dilaporkan. |
| Warna dan memori | Uji pola merah, biru, hijau dan alpha, periksa byte scratch serta piksel canvas nyata. Uji frame tidak berubah, resize, invalidasi paksa, restore dan dua buffer sibuk. Paksa `memory.grow(0)` lalu pertumbuhan riil pada modul tes. Pastikan view direkonstruksi dan warna tetap benar tanpa membaca pointer lama. |
| Worker dan input | Uji transfer buffer kedua arah, urutan input saat overload, duplicate ACK, epoch lama, cancel/blur, ID Nokia Touch, profil tanpa pointer, dua sesi terisolasi dan Worker dihentikan di tengah permintaan. Semua Promise berakhir dan buffer tidak tumbuh tak terbatas. |
| LCDUI dan privasi | `lcdui-form-command-48_0.jar` serta `lcdui-widgets-48_0.jar` untuk command kedaluwarsa, label Unicode, input valid dan terlalu panjang, cancel, restore dan password tanpa prefill atau log. Pastikan event overflow dan kemampuan yang tidak tersedia dilaporkan. |
| Audio | `android-embedding.jar` untuk PCM nonnol, sample rate aktual, kanal dan penghentian. Suntik stall Worker, verifikasi nol pada bagian underrun, penghitung dan pemulihan. Uji flush epoch, mute, resume dan perangkat hilang. Uji sintesis MIDI dengan bank bawaan standard serta penolakan SF2 kustom pada kedua profil. Bedakan pengujian processor sintetis, Worklet sungguhan dan speaker. |
| Storage dan snapshot | Tutup dan buka halaman baru pada origin sama, periksa counter RMS lewat piksel. Uji dua tab menulis bersamaan, quota, DB tidak tersedia, transaksi batal, data terpotong, JAR salah, restore dengan warning dan perlindungan slot setelah rewind. Gagal restore harus mempertahankan sesi yang bisa dilanjutkan. |
| Ketahanan | Ulangi create/run/close minimal 30 kali, termasuk satu trap yang disengaja pada build tes. Pastikan listener, port, lease, Worker dan transaksi kembali ke baseline. Entry point khusus tes tidak boleh ikut paket rilis. |

**Metrik keputusan** — Waktu unduh, compile/instantiate, prepare, first frame dan first PCM. Ukuran paket, peak linear memory, heap JS jika browser mendukung, alokasi ulang scratch, frame ditampilkan/dilewati, p50/p95/p99 waktu tick dan input-ke-piksel, kedalaman antrean audio, underrun per menit, waktu flush RMS. Uji 240×320 dan 480×640 pada kasus statis dan animasi minimal 60 detik setelah warm-up. Sasaran awal 60 Hz memberi 16,67 ms per periode. Laporkan bila meleset. Jangan menyatakan performa 60 FPS universal. Aktivasi OffscreenCanvas atau SAB harus menunjukkan perbaikan terukur pada bottleneck yang relevan.

## 12. Urutan kerja setelah persetujuan

| Inkrement | Hasil dan tes fokus sebelum commit |
| --- | --- |
| SDK5C1 | Spike binding aman dan build minimal. Periksa lockfile, lisensi, CLI, imports/exports, batas memory, pemuatan ES module serta penghentian satu Worker. Hentikan untuk review bila perlu unsafe atau dependensi tambahan. |
| SDK5C2 | Package inspection, prepare, handshake, tick, lifecycle, error dan input. Boot fixture sampai status yang diharapkan dan uji penolakan JAR rusak di browser. |
| SDK5C3 | Canvas, kanal warna, generasi, transfer dua buffer, memory growth dan UI. Verifikasi screenshot atau pembacaan piksel dari canvas, command dan editor terhadap fixture. |
| SDK5C4 | AudioWorklet, dua varian fitur, backpressure, mute, resume, underrun dan tes PCM. Rekam bukti per varian. |
| SDK5C5 | IndexedDB, ekspor, restore, konflik, cleanup, contoh frontend dan panduan integrasi. Buktikan reload lintas proses browser tanpa menghapus data eksperimen pengguna. |
| SDK5C6 | ZIP lokal, pengujian konsumen hasil ekstraksi, matriks browser, pengukuran, audit independen, verifikasi penuh dan dokumentasi keterbatasan. |

Gunakan focused test dan commit per inkrement yang koheren. Usulkan gate `--only web` untuk tes browser sesungguhnya, penyiapan alat CI yang eksplisit dan integrasi dengan `--full` saat SDK5C ditutup. Bila browser wajib tidak tersedia, laporkan belum terverifikasi. Jangan mengganti bukti runtime dengan compile-only. Jalankan juga `--fast`, `--full`, pemeriksaan lisensi, uji isolasi fitur, dan regresi konsumen native. Pertahankan SDK5D untuk pengujian konformitas bersama Rust, native dan web sesuai rencana induk.

**Implementasi preview** - Ikuti [panduan konsumen](../crates/kilox-wasm/README.md) untuk API dan prosedur build yang berlaku. Gunakan direktori per build untuk semua URL relatif. Jalur runtime memakai Worker.postMessage untuk kontrol dan MessageChannel untuk PCM. Batas linker 512 MiB adalah batas maksimum memori linear, bukan jaminan kapasitas perangkat. Perintah Cargo mentah di atas hanya menjelaskan mekanisme. Gunakan skrip build agar identitas aset, lisensi dan batas memori benar. SDK5D dan publikasi tetap di luar lingkup.
