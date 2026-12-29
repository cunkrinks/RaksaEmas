# Desain — Lokasi Database

Status: disetujui 2026-12-29 · Item 1 roadmap · Estimasi ½–1 hari

## Latar belakang

Path DB hardcode `~/emas-app.db` di `db.rs` (`db_path()`). Masalah:
- Di Linux file menampak di home folder pengguna — kurang rapi/privat.
- Perilaku beda-beda antar OS (HOME di Windows/Mac kurang eksplisit).
- User tidak bisa memindahkan DB (mis. ke drive lain / folder sync).

## Keputusan

1. **Default pindah ke folder data per-platform** (crate `directories`):
   - Linux: `~/.local/share/RaksaEmas/raksaemas.db` (XDG data dir — BUKAN `~/.config`; DB itu data, bukan config)
   - Windows: `%APPDATA%\RaksaEmas\raksaemas.db`
   - macOS: `~/Library/Application Support/RaksaEmas/raksaemas.db`
2. **User bisa memilih FOLDER saja** (bukan file) — crate `rfd` (file picker folder native). Nama file DB dikunci → tidak ada risiko user menunjuk file yang salah/rusak.
3. **Folder pilihan disimpan di file config terpisah**: `<folder config platform>/RaksaEmas/config` — teks polos satu baris berisi path folder (tanpa dependency toml). Tidak bisa di dalam DB sendiri (chicken-and-egg: lokasi DB yang mau diubah justru disimpan di DB).
4. **Migrasi sekali** saat upgrade: salin DB lama (`~/emas-app.db`) ke lokasi baru — hanya bila **belum ada file config** (first run) dan **target belum ada**. File disalin byte-per-byte (DB terenkripsi, tidak perlu buka), lalu `kunci_permission` 0600. File lama TIDAK dihapus (jadi backup alami). Setelah migrasi, config ditulis berisi folder default → migrasi tidak terulang.
5. Backup/restore/About/semua pemanggil `db_path()` ikut lokasi baru.

## Struktur kode

- `db_path()` jadi fungsi yang baca lokasi dari `App` (di-cache saat startup), bukan free function hardcoded.
- `App::baru()` → resolve lokasi: baca config → kalau tidak ada, pakai default platform.

## Edge cases

- Folder pilihan user hilang/tidak bisa diakses → fallback ke default + peringatan di status bar (`folder_config_hilang()`), jangan crash.
- DB lama ada DI lokasi baru dan di home sekaligus → migrasi dilewati (target sudah ada); tidak ada penimpaan diam-diam.
- Ganti folder saat DB sudah ada di folder tujuan → ditolak dengan pesan, tidak menimpa.
- Restore backup → tetap tulis ke lokasi aktif saat ini (`Db.path` sesi).

## Keputusan

- **Nama file DB: `raksaemas.db`** (diputuskan 2026-12-29, sinkron dengan rename app). Migrasi mendeteksi nama lama `emas-app.db` di home folder dan di lokasi baru.

## Status implementasi

Selesai 2026-12-29 (commit `95d88ea`, versi 0.4.0). Deviasi dari rencana: config teks polos (bukan toml), migrasi pakai "config ada/tidak" sebagai penanda sekali-jalan (bukan marker terpisah), ganti folder butuh restart app.

## Konsekuensi

- Dependency baru: `directories`, `rfd`.
- User lama perlu tahu DB-nya pindah (disebut di CHANGELOG + notifikasi in-app saat migrasi).
