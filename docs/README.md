# Dokumentasi RaksaEmas

Source of truth detail proyek ada di folder ini.

| Dokumen | Isi |
|---|---|
| [implementation-plan.md](implementation-plan.md) | Rencana semua pekerjaan (fitur, bug fix, lainnya) + status |
| [bug-log.md](bug-log.md) | Semua bug yang pernah ditemukan |
| [design/](design/) | Dokumen desain per fitur / keputusan arsitektur |
| [../CHANGELOG.md](../CHANGELOG.md) | Riwayat perubahan rilis (di root repo, konvensi standar) |

## Konvensi

- Setiap pekerjaan baru (fitur/bug fix) → tambah entri di `implementation-plan.md` SEBELUM coding.
- Bug ditemukan → catat di `bug-log.md` dengan nomor urut, update status saat diperbaiki.
- Keputusan desain penting → catat di `design/<nama-fitur>.md` (latar belakang, opsi, keputusan, konsekuensi).
- Rilis → update `CHANGELOG.md`.
- Perubahan perilaku/fitur user-facing → update `README.md` di root repo seiring update CHANGELOG (jangan sampai README basi).
- Temuan audit/status yang cepat basi TIDAK disimpan di sini; dokumen desain berisiko usang diberi tanggal dan di-review tiap rilis.
