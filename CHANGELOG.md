# Changelog

Riwayat perubahan RaksaEmas. Format mengadaptasi [Keep a Changelog](https://keepachangelog.com/id/1.1.0/).

Konvensi rilis: setiap kali men-tag versi baru, pindahkan isi **[Unreleased]** ke bagian versi baru beserta tanggal, lalu kosongkan kembali [Unreleased].

## [Unreleased]

- (kosong)

## [0.4.0] - 2026-12-29

### Diubah
- **Lokasi database pindah ke folder data per-platform** (crate `directories`):
  - Linux `~/.local/share/RaksaEmas/raksaemas.db` · Windows `%APPDATA%\RaksaEmas\` · macOS `~/Library/Application Support/RaksaEmas/`
  - nama file DB: `emas-app.db` → `raksaemas.db`
  - migrasi otomatis sekali saat startup: DB lama dari home folder disalin ke lokasi baru (file lama tidak dihapus)
- **Ganti folder database**: tombol baru di modal Tentang — pilih folder, file database disalin ke sana, berlaku setelah restart; folder pilihan tersimpan di config platform
- Folder config hilang/tidak bisa diakses → fallback ke folder default dengan peringatan (tidak crash)

## [0.3.0] - 2026-12-29

### Ditambahkan
- **Tab Penjualan 💸** — catat penjualan emas yang tertaut lot pembelian:
  - dropdown lot asal menampilkan tanggal · jenis · varian · sisa gram
  - jumlah dijual berupa dropdown 1..maks sesuai sisa stok (guardrail, tidak bisa melebihi stok)
  - total berat dihitung otomatis dari berat-per-buah lot
  - uang diterima diformat rupiah otomatis saat diketik (titik ribuan)
  - biaya pokok eksplisit per lot; laba/rugi per transaksi; kartu ringkasan (total terjual, uang diterima, laba terealisasi, sisa stok)
  - edit/hapus penjualan; menghapus pembelian yang tertaut otomatis melepas tautan (fallback FIFO)
- **Ekspor Excel 📤** — tombol di tab Inventaris menghasilkan laporan `.xlsx` (sheet Ringkasan, Pembelian, Penjualan, Harga) dengan format Rupiah
- **Inventaris**:
  - kolom **Sisa** per lot: jumlah buah + berat saat ada penjualan (mis. "2 buah · 20 gr", di-highlight hijau)
  - kartu **Laba Terealisasi**; nilai Aset, Profit, Return, dan Zakat haul dihitung setelah dikurangi berat yang terjual
  - label sumber harga buyback (tanggal + nilai/gram) dengan peringatan oranye bila lebih dari 1 hari lalu

### Diubah
- Tombol "Impor dari Excel" → **"Migrasi dari Excel lama"** — hanya untuk format Excel lama (sheet `Inventory` + `Harga History`), bukan format hasil ekspor; pemindahan data antar komputer memakai Backup DB
- Database: tabel baru `sales` + kolom `purchase_id` (migrasi otomatis saat app dibuka; data lama aman)

### Diperbaiki
- Format rupiah live: off-by-one pemisah ribuan ("23000000" kini "23.000.000")
- Teks konfirmasi Reset DB mencakup penjualan

### Lainnya
- Lisensi **MIT** (file `LICENSE`) + baris lisensi di modal Tentang & README

## [0.2.1] - 2026-12-29

Rilis pertama yang berhasil membangun keempat platform sekaligus.

### Ditambahkan
- Icon baru (batang emas + grafik hijau naik, hasil generate AI) untuk semua platform

### Diperbaiki (CI)
- macOS arm64: build dengan `--target` eksplisit agar path binary cocok dengan step packaging
- Windows: vendored OpenSSL (rusqlite bundled-sqlcipher) kini memakai `OPENSSL_SRC_PERL` → Strawberry Perl (perl MSYS2 bawaan runner tidak lengkap)
- Cache cargo dikunci per-matrix (mencegah dua job macOS berebut cache)
- GitHub Actions `checkout`/`upload-artifact`/`download-artifact` → v5 (runtime Node 24)

### Catatan
- Tag `v0.1.0`–`v0.2.0` adalah upaya build yang gagal (bug CI di atas) dan tidak menghasilkan release; digantikan oleh `v0.2.1`

## [0.1.0] — lihat Catatan di atas

Rilis konseptual pertama: aplikasi catatan emas (Inventaris, Harga Hari Ini, Riwayat Harga), enkripsi SQLCipher, scrape harga, impor Excel, backup/restore/reset.
