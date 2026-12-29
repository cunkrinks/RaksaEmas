# RaksaEmas

Aplikasi GUI desktop (Rust + egui) untuk mencatat pembelian emas Antam, memantau
harga, menghitung profit/return/zakat.
Icon: batangan emas + grafik hijau (`assets/icon.png`, konsep B di `../branding/`).

## Unduh (tanpa build)

Setiap rilis punya artifact siap pakai di **Actions → build → run terbaru** (atau Releases saat tag dibuat):
- Linux: `RaksaEmas-linux-x86_64.tar.gz`
- Windows: `RaksaEmas-windows-x86_64.zip` (icon sudah ter-embed di exe)
- macOS: `RaksaEmas-macos-aarch64.dmg` (Apple Silicon) / `RaksaEmas-macos-x86_64.dmg` (Intel)
  - App belum ditandatangani: klik kanan → Open pertama kali.

## Menjalankan

```bash
cargo run --release
```

Database SQLite dibuat otomatis — **terenkripsi AES-256** dengan password yang
kamu buat saat first launch. Lokasinya mengikuti OS (sejak v0.4.0):

- Linux: `~/.local/share/RaksaEmas/raksaemas.db`
- Windows: `%APPDATA%\RaksaEmas\raksaemas.db`
- macOS: `~/Library/Application Support/RaksaEmas/raksaemas.db`

Database lama (`~/emas-app.db`) **termigrasi otomatis** saat first launch ke
versi ini (file lama tidak dihapus). Folder database bisa diganti lewat
**ℹ️ Tentang → 📁 Ubah folder database...** (berlaku setelah restart).

> **Catatan penting untuk pengguna:**
> - Semua data tersimpan **lokal di komputermu** — tidak pernah dikirim ke mana pun.
>   Satu-satunya koneksi internet: mengambil harga emas dari harga-emas.org.
> - **Lupa password = data tidak bisa dipulihkan.** Simpan password di tempat aman.
> - Password minimal 8 karakter.

## Install di Linux (agar icon & launcher benar)

```bash
cargo build --release
mkdir -p ~/.local/bin
cp target/release/raksaemas ~/.local/bin/
# icon: branding/icon-b-batangan-grafik.png -> ~/.local/share/icons/hicolor/512x512/apps/raksaemas.png
# .desktop: ~/.local/share/applications/raksaemas.desktop (lihat repo docs/)
update-desktop-database ~/.local/share/applications
```

Di KDE Plasma, `StartupWMClass=raksaemas` pada `.desktop` wajib dicocokkan dengan
nama binary (WM_CLASS di X11 = argv[0], di Wayland = app_id winit).

## Fitur

| Tab | Penjelasan |
|---|---|
| 📦 Inventaris | Daftar pembelian (nilai aset, profit & zakat otomatis dikurangi berat yang sudah terjual — alokasi FIFO) (tanggal, jenis, varian, **jumlah**, berat total, harga beli). Otomatis menghitung harga jual hari ini (buyback, setelah pajak 1,5% ≥10 jt & admin 10 rb), profit, return, dan haul. Ringkasan: total pengeluaran, total aset, aset haul, zakat 2,5% (haul). Tambah/edit/hapus dengan date picker + dropdown jenis (bisa tambah jenis baru), dan **Migrasi dari Excel lama** (format Excel lama: sheet `Inventory` + `Harga History` — bukan format hasil Ekspor Excel). |
| 💸 Penjualan | Catat penjualan emas (tanggal, berat, uang diterima). Laba/rugi per transaksi dihitung FIFO dari lot pembelian; stok tersedia divalidasi saat input; ringkasan total terjual, uang diterima, laba terealisasi, sisa stok. Tombol **Ekspor Excel** di tab Inventaris menghasilkan laporan .xlsx (Ringkasan/Pembelian/Penjualan/Harga). |
| 💰 Harga Hari Ini | **Auto-refresh saat tab dibuka** (maks. 1x/jam) + tombol **Ambil Harga dari Web** — mengambil harga Antam per gramasi + buyback dari https://harga-emas.org dengan timeout 15 detik (pesan jelas saat offline). Bisa disimpan ke riwayat. |
| 📈 Riwayat Harga | Grafik + tabel harga beli/gram dan buyback/gram per hari. Sumbu X = tanggal nyata; tampilan awal 12 bulan terakhir s/d hari ini; zoom dimatikan; geser hanya horizontal (kanan mentok hari ini, kiri mentok data tertua); sumbu Y otomatis pas ke semua data. |

Manajemen data (tab Inventaris): **Migrasi dari Excel lama** (hanya untuk format Excel lama — laporan hasil Ekspor tidak bisa diimpor; gunakan Backup DB untuk memindahkan data), **Backup DB** (salin ke file .db), **Pulihkan dari Backup** (timpa data saat ini, dengan konfirmasi), dan **Reset DB** (kosongkan pembelian & riwayat, dengan konfirmasi).

## Rumus (menyesuaikan Excel)

- Harga jual hari ini (bersih) = berat × buyback/gram, **dikurangi**:
  - pajak 1,5% jika total ≥ Rp 10 juta (di bawah itu tanpa pajak)
  - biaya admin Rp 10.000
- Profit = harga jual bersih − total harga beli
- Zakat = 2,5% × **aset yang sudah masuk haul** (pembelian berumur ≥ 1 tahun)
- Harga + pajak (tabel harga hari ini) = harga dasar × 1,0025 (PPN 0,25%)

Verifikasi silang dengan Excel: 25 gr @ buyback 2.438.000 → 60.950.000 − 914.250 − 10.000 = 60.025.750 ✓

## Catatan / batasan

- Harga buyback di Excel memakai tabel resmi Antam per gramasi (diskon beda per
  berat). Aplikasi ini memakai buyback per gram × berat — selisihnya kecil (~1–2%).
  Jika ingin model persis Excel, bisa ditambah tabel buyback per gramasi.
- Scraping bergantung pada struktur HTML harga-emas.org. Jika situs berubah,
  jalankan `cargo test -- --ignored` untuk mengecek parser.

## Struktur kode

- `src/main.rs` — UI (4 tab) & state aplikasi
- `src/db.rs` — SQLite (tabel `purchases`, `sales`, `price_history`) + lokasi/config database
- `src/scraper.rs` — ambil & parse harga dari harga-emas.org
- `src/excel.rs` — impor data dari Excel lama (format sheet `Inventory` + `Harga History`)
- `src/export.rs` — ekspor laporan .xlsx (Ringkasan/Pembelian/Penjualan/Harga)

## Lisensi

[MIT](LICENSE) — © 2026 cunkrink

## Test

```bash
cargo test              # parser (offline) + impor Excel
cargo test -- --ignored # cek parser terhadap situs live
```