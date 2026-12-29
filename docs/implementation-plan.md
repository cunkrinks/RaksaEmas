# Implementation Plan — RaksaEmas

Dokumen master untuk SEMUA rencana pekerjaan: fitur, bug fix, dan lainnya.
Setiap item punya status: `todo` | `in-progress` | `done` | `dropped`.

## Roadmap aktif

| # | Item | Rilis | Estimasi | Status |
|---|------|-------|----------|--------|
| 1 | Lokasi DB: default folder data per-platform + user bisa pilih folder | v0.4.0 | ½–1 hari | done (kode, commit 95d88ea; menunggu tag rilis v0.4.0) |
| 2 | Emas multi-brand: Galeri24 & UBS | v1.0.0 | 4–6 hari | todo |

Urutan pengerjaan: **1 → 2**. Item 1 rilis kecil dulu (quick win + validasi CI); item 2 bump major ke v1.0.0 karena perubahan skema DB bersifat breaking (DB baru tidak bisa dibuka versi lama) dan perubahan arsitektural besar.

---

## Item 1 — Lokasi DB (v0.4.0)

Detail desain: [design/lokasi-db.md](design/lokasi-db.md)

Langkah:
1. [x] Crate `directories` untuk folder data per-platform (Linux `~/.local/share/RaksaEmas/`, Windows `%APPDATA%\RaksaEmas\`, macOS `~/Library/Application Support/RaksaEmas/`).
2. [x] File konfigurasi terpisah: `<folder config platform>/RaksaEmas/config` (teks polos: satu baris path folder). Tidak bisa di dalam DB (chicken-and-egg).
3. [x] UI pilih **folder** (bukan file; `rfd::FileDialog::pick_folder`) di modal Tentang — nama file DB dikunci `raksaemas.db`; lokasi baru berlaku setelah restart.
4. [x] Migrasi sekali saat upgrade: salin DB lama `~/emas-app.db` ke lokasi baru (hanya bila belum ada config & target belum ada); file lama tidak dihapus; permission 0600 dijaga.
5. [x] Backup, restore, dan halaman Tentang ikut path baru (`Db` menyimpan path sesi).

Implementasi: commit `95d88ea` · test: `migrasi_lokasi_dari_home` (db.rs).

**Keputusan (2026-12-29):** nama file DB diganti menjadi `raksaemas.db`; migrasi mendeteksi nama lama (`emas-app.db`).

---

## Item 2 — Emas multi-brand (Galeri24 & UBS) (v1.0.0)

Detail desain: [design/multi-brand.md](design/multi-brand.md)

Keputusan scope (2026-12-29): **hanya brand yang punya sumber harga publik** — Galeri24 & UBS, sumber `galeri24.co.id/harga-emas`. Brand tanpa sumber publik (Emasku/Hartadinata, dll) → backlog.

Langkah:
1. [ ] **Spike (risk item, kerjakan pertama):** verifikasi HTML mentah `galeri24.co.id/harga-emas` bisa diambil `ureq` (bukan JS-render). Kalau gagal → cari alternatif agregator.
2. [ ] Skema DB: harga & buyback per-brand (per gramasi), migrasi data lama jadi `brand='Antam'`.
3. [ ] Kalkulasi jual per-brand & per-gramasi (buyback tidak linear per gram — terbukti dari data Galeri24).
4. [ ] Scraper galeri24.co.id + UI: pilihan brand, tabel harga per brand.
5. [ ] Redesign tab Riwayat: satu grafik + toggle metrik (Beli/Buyback) + legend interaktif per brand; **tabel dihapus** (data tetap di DB).

---

## Backlog (ditunda / di-drop)

| Item | Status | Alasan |
|------|--------|--------|
| Source harga API kustom milik user (fitur lama #2) | dropped (2026-12-29) | Tidak ada API nyata untuk diuji; engine generik tanpa pemakai = spekulatif. Tinjau ulang kalau nanti ada API konkret. |
| Riwayat harga dalam bentuk tabel | ditolak (2026-12-29) | Diputuskan cukup grafik; data tetap utuh di DB, bisa diekspor xlsx. |

**Catatan supported brands (keputusan 2026-12-29):** aplikasi hanya support brand dengan sumber harga bawaan — **Antam, Galeri24, UBS**. Brand lain (mis. Emasku/Hartadinata) tidak di-support dan TIDAK masuk backlog; note ini dicantumkan di README/halaman Tentang saat fitur multi-brand rilis.
