# Desain — Emas Multi-Brand (Galeri24 & UBS)

Status: disetujui 2026-12-29 · Item 2 roadmap · Estimasi 4–6 hari · Target v1.0.0 (bump major: skema DB breaking)

## Latar belakang

Aplikasi sekarang Antam-sentris: scraper hanya harga-emas.org (Antam), `price_history` satu seri global (date PRIMARY KEY), dan `jual_bersih()` pakai satu `buyback_per_gram` global. Padahal user bisa punya emas brand lain.

## Temuan riset (2026-12-29)

- **`galeri24.co.id/harga-emas`** (resmi Galeri24, anak usaha Pegadaian): tabel **Harga Jual + Buyback per gramasi** untuk GALERI 24, UBS, ANTAM, ANTAM NON PEGADAIAN, Lotus Archi, Dinar G24, dll. Konten ter-extract bersih via fetch biasa.
- UBS juga punya halaman buyback resmi (`ubslifestyle.com/harga-buyback-hari-ini`) — cadangan.
- Agregator pihak ketiga (`harga-emas.co.id`, `logamspot.id`) merangkum Antam/UBS/Galeri24 — cadangan kalau situs resmi berubah.
- **Emasku (Hartadinata): tidak ada sumber harga publik** → di luar scope.
- **Buyback tidak linear per gram** (contoh Galeri24: 1 gr → Rp 2.184.000/gr; 25 gr → Rp 2.169.160/gr) → model satu-angka-global tidak valid untuk multi-brand.

⚠️ Belum terverifikasi: apakah HTML **mentah** galeri24.co.id mengandung angka (bukan hanya hasil render JS). Ini **spike langkah pertama**; kalau gagal, fallback ke agregator atau tunda.

## Keputusan scope

- v1.0.0 hanya brand dengan sumber publik: **Galeri24 & UBS** (satu scraper yang sama). Antam tetap via harga-emas.org seperti sekarang.
- **Supported brands:** aplikasi hanya support brand dengan sumber harga bawaan (Antam, Galeri24, UBS). Brand tanpa sumber publik (Emasku/Hartadinata, dll) tidak di-support — tidak masuk backlog; note dicantumkan di README/Tentang saat rilis.
- Feature "source API kustom" di-drop → tidak ada engine generik; tambah brand = tambah scraper konkret.

## Yang sudah siap (tidak perlu diubah)

- `purchases.jenis`/`varian` sudah bebas teks → inventaris multi-brand jalan.
- FIFO + penjualan tertaut `purchase_id` → brand-agnostic, jalan apa adanya.

## Perubahan

### 1. Skema DB

- `price_history` → per-brand: kunci `(date, brand)`, kolom `beli_pergram`, `buyback_pergram` (referensi **1 gram**, sama seperti Antam sekarang).
- Tabel buyback per gramasi untuk kalkulasi jual: `(brand, berat_gr, harga_jual, harga_buyback)` dari scraper.
- Migrasi: data lama → `brand='Antam'` (backfill, idempoten).

### 2. Kalkulasi jual

- `jual_bersih(berat, buyback_per_gram)` → cari buyback per gramasi brand dari tabel scraper (interpolasi/ambil terdekat), bukan satu angka global.
- Aturan pajak 1,5% (≥ Rp 10 jt) dan biaya admin Rp 10.000 tetap berlaku lintas brand (belum ada info berbeda per brand).

### 3. Scraper + UI

- `scraper.rs`: parser galeri24.co.id (pola sama dengan parser harga-emas.org sekarang: strip_tags → cari tabel).
- UI "Harga Hari Ini": pilihan brand sebelum fetch; tabel harga per brand (berat, jual, buyback).
- `purchases.jenis` dibatasi dropdown brand dikenal (+ isi bebas untuk yang lain) — menjaga konsistensi agregasi.

### 4. Tab Riwayat (redesign)

- **Tabel dihapus** (keputusan 2026-12-29) — data tetap di DB, bisa diekspor xlsx.
- **Satu grafik** untuk semua brand, **toggle metrik** (● Beli / ○ Buyback) di atas grafik → maks. 1 garis per brand, menghindari spaghetti 2N garis.
- **Legend interaktif** (`Legend::interactive`): klik nama brand untuk show/hide.
- Kode grafik sekarang (lock sumbu Y, clamp scroll X, `label_formatter`) dipakai ulang utuh.

## Risiko

| Risiko | Mitigasi |
|---|---|
| galeri24.co.id JS-render /anti-bot | Spike pertama; fallback agregator (harga-emas.co.id) |
| Skema ubah migrasi DB terenkripsi | Migrasi = buka DB lama dengan password, tulis ke skema baru dalam koneksi yang sama |
| Buyback berubah sewaktu-waktu di situs | Snapshot per hari ke price_history sudah menyimpan riwayat harian |
