<p align="center"><img src="ikon.png" width="96" alt="Ikon Tag Wajah"></p>

<h1 align="center">Tag Wajah</h1>

<p align="center">
Aplikasi Windows yang mengenali wajah di foto-fotomu, lalu menulis nama orangnya ke kolom <b>Tags</b> di setiap foto.<br>
Setelah itu kamu cukup mengetik <code>tag:Mama</code> di File Explorer untuk menemukan semua foto Mama.
</p>

<p align="center">
<a href="https://github.com/EEDTAN/tag-wajah/releases/latest"><img src="https://img.shields.io/github/v/release/EEDTAN/tag-wajah?label=Unduh&color=5A0A29" alt="Unduh"></a>
<a href="https://sociabuzz.com/ewrofficial/tribe"><img src="https://img.shields.io/badge/Dukung-Sociabuzz-F9C99A" alt="Dukung lewat Sociabuzz"></a>
</p>

![Daftar orang](docs/orang.png)

## Kenapa dibuat

Foto keluarga biasanya menumpuk ribuan dalam satu folder. Mencari foto yang ada Nenek atau foto Ayah bersama Ibu berarti membuka satu per satu.

Windows sebenarnya punya kolom Tags di foto (klik kanan → Properties → Details → Tags), dan File Explorer bisa mencari isinya. Masalahnya, mengisi kolom itu satu per satu untuk ribuan foto jelas tidak mungkin. Tag Wajah mengerjakan bagian yang melelahkan itu.

## Cara pakai

1. Buka aplikasi, klik **Pilih folder foto**. Foto di dalam subfolder ikut dibaca.
2. Tunggu sampai pemindaian selesai. Wajah yang mirip dikumpulkan dalam satu kartu. Kalau komputermu punya kartu grafis (NVIDIA, AMD, atau Intel), aplikasi memakainya dan pemindaian pertama kira-kira 3–4 menit untuk 1.000 foto. Tanpa kartu grafis, prosesor yang bekerja dan waktunya bisa 10–15 menit. Pemindaian berikutnya hanya membaca foto baru.
3. Ketik nama di kartu **Siapa ini?**, lalu tekan Enter. Nama yang sudah pernah dipakai muncul sebagai daftar saat kolomnya diklik, jadi cukup klik saja.
4. Klik **Tulis ke tag foto** di panel kanan. Nama-nama masuk ke kolom Tags setiap foto.
5. Di File Explorer, buka folder fotonya lalu ketik `tag:Mama` di kotak pencarian.

Kalau nanti kamu menambah foto baru ke folder yang sama dan memindai ulang, wajah yang sudah pernah diberi nama langsung dikenali.

![Halaman awal](docs/beranda.png)

## Fitur

**Atur tampilan kartu.** Tombol kecil di kanan atas mengatur bentuk kartu (kotak atau persegi panjang ke bawah) dan ukurannya (besar, sedang, kecil). Ukuran kecil memuat lebih banyak wajah sekaligus. Pilihan terakhir diingat.

![Kartu persegi panjang ukuran sedang](docs/kartu-tinggi.png)

**Halaman per orang.** Klik kartu seseorang untuk melihat semua fotonya. Kalau ada foto yang salah masuk, arahkan mouse ke foto itu lalu klik **Bukan dia**.

![Halaman satu orang](docs/detail.png)

**Membetulkan langsung di foto.** Klik sebuah foto untuk membukanya besar. Setiap wajah diberi kotak dan label nama. Klik labelnya untuk memilih nama lain, mengetik nama baru, atau menandai wajah itu bukan siapa-siapa. Kalau wajah itu belum punya nama, semua foto di kartunya ikut diberi nama yang sama.

![Penampil foto](docs/penampil.png)

**Hanya subjek utama yang ditanyakan.** Kartu **Siapa ini?** dibuat untuk wajah jelas yang paling besar di foto dan orang di dekatnya. Orang latar yang jauh, wajah yang tidak jelas, patung, boneka, dan kartun dilewati. Orang yang sudah kamu beri nama tetap dikenali walaupun wajahnya kecil. Penyaring patung kadang keliru; kalau ada orang yang terlewat, pakai **Tambah nama** di bawah ini.

**Wajah menyamping atau buram tetap dicocokkan.** Kelompok dibentuk dari wajah yang jelas dulu. Wajah yang menyamping, buram, atau tertutup masker lalu dibandingkan dengan wajah-wajah tiap orang, dan masuk kalau cukup mirip. Yang mirip ke dua orang sekaligus tidak dipaksakan. Sisanya digabung dengan sesamanya di saringan **Kurang jelas** untuk kamu beri nama.

**Orang yang cuma lewat tidak ditanyakan.** Wajah yang jelas baru jadi kartu kalau orangnya ada di minimal 2 foto. Wajah yang tidak jelas dan orang yang sudah bernama tetap tampil walaupun cuma sekali. Buram tidak masalah selama ciri wajahnya masih terbaca.

**Nama yang sudah tertulis tidak berubah sendiri.** Setelah nama ditulis ke tag foto, hanya kamu yang bisa mengganti atau menghapusnya.

**Gambar kecil disimpan di komputermu.** Foto dan wajah langsung muncul saat digulir, tanpa membaca foto aslinya lagi. Simpanannya ada di `%LOCALAPPDATA%\TagWajah\gambar`, sekitar 430 MB untuk 10.000 foto, dan boleh dihapus kapan saja.

**Tambah nama sendiri.** Kalau masih ada orang yang terlewat, buka fotonya lalu klik **Tambah nama** di pojok kanan bawah. Pilih namanya atau ketik nama baru. Saringan **Foto tanpa nama** di halaman utama menampilkan semua foto yang belum ada namanya, jadi mudah dicek satu per satu.

![Tambah nama sendiri](docs/tambah.png)

**Cari foto bersama.** Pilih dua orang atau lebih, dan yang muncul hanya foto yang ada mereka semua.

![Cari foto bersama](docs/cari.png)

## Yang perlu diketahui

- **Foto tidak dipindah dan gambarnya tidak diubah.** Yang ditulis hanya kolom Tags. Tanggal "Date modified" file akan berubah karena isinya bertambah.
- **Semua jenis foto dipindai:** JPG, PNG, HEIC (foto iPhone), TIFF, WebP, BMP, dan GIF. Video tidak ikut.
- **Yang bisa diberi tag: JPG, PNG, HEIC, dan TIFF.** WebP, BMP, dan GIF tidak punya kolom Tags di Windows. Wajah di foto itu tetap dikenali dan tetap muncul di aplikasi, tapi namanya tidak bisa ditulis ke file. Panel kanan menunjukkan berapa foto seperti itu.
- **Tag kamu sendiri aman.** Kalau sebuah foto sudah punya tag buatanmu, tag itu dibiarkan. Aplikasi hanya mengganti nama yang dulu ditulisnya sendiri.
- **Tag ikut terbawa** saat foto disalin, dikirim lewat WhatsApp sebagai *Dokumen*, atau disimpan di Google Drive, OneDrive, Dropbox, dan sejenisnya. Tag **hilang** kalau foto dikirim lewat WhatsApp sebagai foto biasa, karena WhatsApp mengompres ulang gambarnya.
- **Semua berjalan di komputermu.** Tidak ada foto yang diunggah ke mana pun. Data nama dan hasil pindai disimpan di `%LOCALAPPDATA%\TagWajah`.
- **Model wajah diunduh sekali** (sekitar 280 MB) saat pertama dipakai, dari rilis resmi [insightface](https://github.com/deepinsight/insightface) (buffalo_l). Model itu berlisensi khusus untuk penggunaan non-komersial.
- **Model penyaring patung juga diunduh sekali** (64 MB): CLIP ViT-B/32 dari [Xenova/clip-vit-base-patch32](https://huggingface.co/Xenova/clip-vit-base-patch32).

## Memasang

Unduh `TagWajah-x.y.z-Setup.exe` dari halaman [Releases](https://github.com/EEDTAN/tag-wajah/releases/latest), lalu jalankan. Tidak perlu izin administrator. Butuh Windows 10 atau 11 64-bit.

## Membangun sendiri

Butuh Rust, Inno Setup 6, dan DLL dari paket Python `onnxruntime-directml`. Unduh wheel-nya (`pip download onnxruntime-directml --no-deps`), buka sebagai zip, lalu arahkan `TW_ORT` ke folder `onnxruntime\capi` di dalamnya.

```
cargo test --release
python bangun.py
```

Installer muncul di folder `rilis\`. Gambar layar di README dibuat dari foto kartun buatan `buat_demo.py`, jadi tidak ada wajah sungguhan di repo ini.

Dibuat dengan [egui](https://github.com/emilk/egui), [ONNX Runtime](https://onnxruntime.ai/), dan model wajah dari [insightface](https://github.com/deepinsight/insightface).

## Dukung

Kalau aplikasi ini membantu, kamu bisa mendukung lewat [Sociabuzz](https://sociabuzz.com/ewrofficial/tribe).
