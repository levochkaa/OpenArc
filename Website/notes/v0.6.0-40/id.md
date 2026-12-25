OpenArc 0.6.0 menghadirkan browser desktop versi stabil di Windows dan Linux. Aplikasi Mac kini memakai antarmuka Rust dan GPUI yang sama dengan keduanya.

## Di semua desktop

- Ciutkan Ruang tanpa kehilangan pandangan atas tab saat ini, bahkan di dalam folder. Seret tab yang disematkan ke bawah Tab Baru untuk melepas sematannya, bahkan saat daftar kosong.
- Pilih tema saat penyiapan. Atur warnanya di editor yang sama dengan yang nanti Anda pakai di Ruang.
- Arahkan pointer untuk melihat pratinjau Obrolan. Di pratinjau, Anda bisa menulis, memulai percakapan, atau membuka lagi yang lama. Gunakan Cmd+B di Mac atau Ctrl+B di Windows dan Linux agar Obrolan tetap terbuka.
- Tab yang dibuka agen muncul bersama di sidebar. Asisten opsional memakai pi 1.11.0.
- Temukan Laporkan Masalah di bilah perintah. Anda yang menentukan apakah log diagnostik sesi saat ini dilampirkan. Log tidak memuat alamat web.
- Kami mengurangi beban kerja saat berganti tab, saat animasi sidebar, dan saat diam. Toko ekstensi kini menyebut OpenArc pada tombol instal dan hapus.

## Mac

- Antarmuka baru mempertahankan profil, Ruang, dan tab Anda. Unduhan Universal berjalan di Apple silicon dan Intel.
- Pilih cara memutar video yang dilindungi di Pengaturan. Opsi eksperimental FairPlay menjaga halaman yang didukung tetap di Chromium bersama ekstensi Anda. WebKit tersedia sebagai cadangan.
- Judul pada permintaan ekstensi kini tetap terlihat, dan konfirmasinya tetap di layar.
- Edisi dengan Ladybird menyertakan Ladybird 2026.51.1.

## Windows

- Ada penginstal terpisah untuk x64 dan Arm64.

## Linux

- OpenArc untuk x86_64 tersedia sebagai AppImage, paket Debian, dan RPM. OpenArc mendukung X11 dan Wayland native.
- Gunakan `openarc serve` untuk menjalankan browser tanpa layar. Lewat baris perintah, Anda bisa masuk ke akun, membuka halaman, dan mengunduh file.

## Tab, pencarian, dan sinkronisasi

- Saat sinkronisasi mati, profil baru menyimpan tab sampai Anda menutupnya. Interval arsip otomatis yang sudah ada tetap seperti yang Anda atur.
- Pencarian situs kustom disinkronkan antarperangkat dengan akun yang sama. Katalog kini memuat arXiv, Apple Developer, dan Yelp.
- Ruang Anda yang sudah ada tetap tersimpan saat Anda masuk. Folder yang terbuka atau diciutkan tetap sama di semua perangkat.

