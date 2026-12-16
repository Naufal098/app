# Catatan diskusi: LiveChat HI OPANG

Dibuat agar diskusi bisa dilanjutkan di akun lain. Tempel file ini di chat baru lalu tulis "lanjutkan dari catatan ini".

## Tujuan
- Aplikasi desktop untuk memantau chat live TikTok dan YouTube (plus webhook Saweria di versi Electron lama).
- Pengguna tidak bisa coding: hasil harus jadi dan simpel dipakai (`.exe`, klik dua kali).
- Ingin sangat ringan di RAM (target idle di bawah 30 MB). Versi Electron idle sekitar 92 MB. Sudah diputuskan: tulis ulang ke **Rust native** (egui), UI boleh berubah asal fungsi sama.

## Versi yang sudah dibuat
- Electron (v0.5.x sampai v0.5.23): fitur lengkap, termasuk Saweria dan tampilan HP. Folder kerja: `/tmp/build` (tidak persisten).
- **Rust native v1 sampai v9** (terbaru: `LiveChat-Rust-Native-v9`, lalu v10 setelah perbaikan baris link). Kode sumber ada di dalam ZIP, folder `kode-sumber`.

## Keputusan UI (dari pengguna)
- Chat maksimal 300 pesan, yang lama otomatis terhapus. Link dan chat tidak disimpan; tiap buka aplikasi mulai bersih.
- Tombol pin "selalu di atas" mati secara awal.
- Tiap blok (Link, Statistic, Notifikasi) bisa disembunyikan/ditampilkan dengan ikon mata di Pengaturan; chat mengisi ruang kosong.
- Pengaturan: opasitas, ukuran tulisan chat, ukuran username (berlaku juga di notifikasi), filter komentar/gift/share/follow/join, ukuran jendela kecil/sedang/besar.
- Notifikasi hanya gift (dengan jumlah), share, follow. Teks follow: **FOLLOWER BARU**.
- **Join Live**: banner di bawah tulisan LIVE CHAT (foto profil, username, "TikTok baru bergabung"), tampil beberapa detik lalu hilang; tidak masuk daftar notifikasi.
- Badge hanya di chat di samping username: nama fanbase (beda tiap streamer), MOD, MEMBER, level.
- Chat YouTube dan TikTok bisa dipisah per kolom (tombol Pisah/Gabung); tiap kolom punya tombol panah bawah untuk kembali ke pesan terbaru.
- Kartu Statistic: garis warna di atas (merah YouTube, biru TikTok), angka penonton dan like di tengah.
- Nama panjang otomatis mengecil agar satu baris.
- Footer sosial media (Discord, YouTube, TikTok, Instagram).
- Margin kiri-kanan dan jarak antar blok harus seragam; sudut jendela bulat tanpa kotak di belakang.
- Baris link TikTok/YouTube: kolom isian dan tombol pas selebar blok, sejajar antar baris.

## Teknis penting
- TikTok memakai crate Rust `piratetok-live-rs` (tanpa server tanda tangan berbayar). Status "menyambung ulang" kini menampilkan alasan dari pustaka; log di `livechat-log.txt`.
- YouTube: pembaca chat dan statistik sendiri (halaman popout, cadangan halaman tonton). Like dibaca dari pembaruan live.
- Sudut bulat jendela: dipotong lewat Windows API (`SetWindowRgn`), bukan transparansi.
- Cara build: Rust 1.97 + target `x86_64-pc-windows-gnu`, NASM dan mingw dibutuhkan; dibuat dari lingkungan Linux.

## Overlay OBS (v12)
- Server kecil di `127.0.0.1:7421` (cari port kosong sampai 7440) melayani `/overlay` (halaman) dan `/overlay-events` (SSE). OBS: Sources > Browser > tempel link dari Pengaturan > Salin; ukuran 500x800.
- 5 gaya: Bersih, Gelembung, Bubble, Cozy, Pixel. Opsi: foto profil, logo platform, gift/follow di overlay, ukuran huruf. Tombol Pratinjau membuka demo di peramban.
- Pengiriman ke overlay lewat utas terpisah (tidak bergantung loop tampilan), jadi tetap jalan saat jendela diminimalkan.
- Belum ada: koneksi OBS WebSocket (status live/bitrate, konek-ulang saat OBS mulai live), gaya Anime, editor gaya sendiri.
- Terinspirasi aplikasi Sicht (lihat bagian Referensi).

## Masalah TikTok "ttwid" (terbaru)
- Gejala: status "menyambung ulang ... Alasan: ttwid acquisition failed ... no ttwid cookie after 8 attempts (http 200)". Artinya TikTok membalas OK tapi tidak memberi cookie `ttwid`; sering terjadi sementara setelah terlalu banyak percobaan atau karena jaringan/IP.
- Perbaikan di v11: pustaka `piratetok-live-rs` disalin ke folder `vendor/` (lisensi 0BSD) dan diubah: permintaan lebih mirip peramban (header Accept, Sec-Fetch, bergantian 3 URL), pool user-agent hanya Windows, dan **kolom opsional di Pengaturan untuk menempel nilai cookie `ttwid`** dari Chrome (F12 > Application > Cookies > tiktok.com > ttwid > Value).
- Saran ke pengguna: jangan klik CONNECT berulang, tunggu 10-30 menit, coba jaringan lain (hotspot/VPN), atau pakai ttwid manual.
- Belum teruji dengan TikTok asli.

## Belum ada / belum teruji
- Webhook Saweria dan tampilan HP belum dipindah ke Rust.
- Foto profil/emoji gambar hanya teruji dengan data kosong; koneksi TikTok/YouTube asli belum bisa diuji dari lingkungan pengembangan (tidak ada internet).
- Nama berhuruf China/Korea/Jepang dan beberapa simbol masih bisa tampil sebagai kotak.
- RAM versi Rust belum diukur di Windows pengguna.
- Sudut jendela bulat (SetWindowRgn) belum teruji di Windows asli.

## Langkah berikutnya yang disarankan
1. Pengguna menjalankan versi terbaru, kirim screenshot Task Manager (RAM idle dan saat live) dan `livechat-log.txt` kalau ada yang gagal.
2. Perbaiki masalah koneksi TikTok/YouTube berdasarkan log.
3. Pindahkan webhook Saweria dan opsi font CJK jika diminta.

## Referensi: aplikasi Sicht (dari catatan sesi lain, 15 Des 2026)
- Aplikasi live chat TikTok/YouTube, 1 file `sicht.exe` 34 MB, RAM di bawah 70 MB dengan banyak fitur.
- **Rust**, UI **Slint 1.19.1 dengan software renderer** (tiny-skia + softbuffer + winit): tanpa GPU/OpenGL, tanpa WebView, satu proses.
- Jaringan: tokio + reqwest/hyper + tokio-tungstenite. TikTok lewat layanan EulerStream (butuh API key) + endpoint TikTok langsung; YouTube lewat `youtubei/v1/live_chat/get_live_chat`.
- Ada overlay OBS (server HTTP lokal, SSE), koneksi OBS WebSocket, TTS Edge, Saweria, filter bot.
- Dugaan sebab ringan: tanpa browser engine, UI digambar CPU, satu runtime async, tanpa database/riwayat.
- Relevansi: HI OPANG memakai egui + OpenGL (glow), bukan software renderer. RAM versi Rust HI OPANG belum diukur. Opsi: ukur dulu; coba renderer CPU; atau pindah ke Slint; kurangi font/gambar yang dimuat.
