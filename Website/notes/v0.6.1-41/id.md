OpenArc 0.6.1 membuat video tetap terlihat saat Anda meninggalkan jendela, kembali menjalankan ekstensi Manifest V2, dan memungkinkan Anda memilih edisi di Windows dan Linux.

## Di semua desktop

- Tinggalkan jendela saat video diputar, dan video itu berpindah ke Gambar dalam Gambar. Saat Anda kembali, video itu kembali ke tabnya. Anda dapat menonaktifkannya dengan satu pengaturan di bagian Lanjutan.
- Tombol Kembali ke Tab di Gambar dalam Gambar kini membawa jendela OpenArc ke depan.
- Ekstensi Manifest V2 tetap berfungsi, termasuk uBlock Origin versi penuh.
- Panel samping ekstensi yang berubah di setiap tab kini terbuka lagi, dan pop-up yang menutup sendiri kini benar-benar hilang. Ekstensi yang disematkan dan tombol toolbar memiliki bentuk dan efek arahkan kursor yang sama.
- Agen dapat masuk dengan info login dari 1Password Anda. Untuk kata sandi yang disimpan di OpenArc, Anda cukup mengonfirmasi sekali sehari untuk setiap agen.
- Tab latar belakang dengan grafis 3D melepaskan memori video yang dipakainya.
- Ikon situs tetap ada di sidebar setelah koneksi terputus.
- Huruf yang berekor, seperti g dan y, tidak lagi terpotong di label dan kolom teks.
- Kami meninjau antarmuka dalam 46 bahasa, memperbaiki istilah yang salah, dan menerjemahkan bagian yang masih berbahasa Inggris.

## Mac

- Gunakan kunci sandi dari Rantai Kunci iCloud dan 1Password melalui jendela Google Chrome. OpenArc menawarkan kunci sandinya sendiri terlebih dahulu. Pengaturan ini aktif jika Google Chrome terinstal.
- Apple silicon dan Intel kini memiliki unduhan terpisah, masing-masing sekitar setengah ukuran sebelumnya. Image disk Universal masih tersedia, dan pembaruan memilih build yang tepat untuk Mac Anda.
- Instal dengan Homebrew: `brew install levochkaa/tap/openarc`.

## Windows dan Linux

- Pilih edisi di Pengaturan ▸ Umum. Edisi default hanya berisi mesin Chrome dan ukuran unduhannya lebih kecil. Edisi Lengkap menambahkan Ladybird. Dua edisi lainnya hanya berisi Ladybird atau hanya memakai tampilan web sistem.
- Instalasi Windows dan AppImage dari sebelum versi ini tetap memakai edisi Lengkap. Paket `openarc` untuk apt dan dnf tidak lagi menyertakan Ladybird: instal `openarc-full` untuk mempertahankannya.

## Linux

- Di Linux, Anda juga dapat menginstal OpenArc dengan Flatpak, Nix, atau Arch PKGBUILD.
- Di Linux, fitur impor menemukan folder profil Firefox dan LibreWolf yang lebih baru.
