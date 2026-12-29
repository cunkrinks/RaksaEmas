use rusqlite::{params, Connection};
use chrono::NaiveDate;

pub struct Purchase {
    pub id: i64,
    pub tanggal: NaiveDate,
    pub jenis: String,
    pub varian: String,
    pub jml: i64,
    pub berat_gr: f64, // berat TOTAL (jml × berat per buah)
    pub harga_beli: f64, // total harga beli (sudah termasuk pajak, sesuai Excel)
}

pub struct Sale {
    pub id: i64,
    pub tanggal: NaiveDate,
    pub berat_gr: f64,
    pub harga_jual: f64, // total uang yang diterima saat menjual
    /// lot pembelian asal (NULL = tidak tertaut, biaya pokok via FIFO)
    pub purchase_id: Option<i64>,
}

pub struct PricePoint {
    pub date: NaiveDate,
    pub beli_pergram: f64,
    pub buyback_pergram: f64,
}

pub struct Db {
    conn: Connection,
    /// password sesi ini (hanya di memori, untuk buka ulang setelah restore)
    key: String,
    /// lokasi file DB saat koneksi ini dibuka (backup/restore pakai ini)
    path: std::path::PathBuf,
}

pub const NAMA_DB: &str = "raksaemas.db";

/// Folder default per-platform (mis. ~/.local/share/RaksaEmas di Linux).
pub fn folder_default() -> Option<std::path::PathBuf> {
    directories::BaseDirs::new().map(|b| b.data_dir().join("RaksaEmas"))
}

/// File config berisi folder DB pilihan user (folder config platform).
fn config_path() -> Option<std::path::PathBuf> {
    directories::BaseDirs::new().map(|b| b.config_dir().join("RaksaEmas").join("config"))
}

fn baca_config() -> Option<std::path::PathBuf> {
    let teks = std::fs::read_to_string(config_path()?).ok()?;
    let folder = teks.trim();
    if folder.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(folder))
    }
}

/// Simpan folder DB pilihan user ke file config (teks polos: satu baris path).
pub fn tulis_config(folder: &std::path::Path) -> Result<(), String> {
    let cfg = config_path().ok_or("folder config tidak dikenali di OS ini")?;
    if let Some(dir) = cfg.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("gagal buat folder config: {e}"))?;
    }
    std::fs::write(&cfg, folder.display().to_string()).map_err(|e| format!("gagal menyimpan config: {e}"))
}

/// Folder database aktif: folder dari config bila masih ada, kalau tidak
/// fallback ke default platform (jangan crash kalau folder hilang).
pub fn folder_db() -> std::path::PathBuf {
    if let Some(f) = baca_config() {
        if f.is_dir() {
            return f;
        }
    }
    folder_default().unwrap_or_else(|| ".".into())
}

/// true bila folder dari config tidak bisa diakses (untuk peringatan di UI).
pub fn folder_config_hilang() -> bool {
    baca_config().is_some_and(|f| !f.is_dir())
}

pub fn db_path() -> std::path::PathBuf {
    folder_db().join(NAMA_DB)
}

/// Migrasi sekali saat startup: salin DB lama dari home folder ke lokasi baru.
/// Hanya jalan kalau belum ada config (first run setelah upgrade) dan file lama
/// ada tapi yang baru belum. File lama tidak dihapus (jadi backup alami).
pub fn migrasi_lokasi() -> Option<String> {
    let cfg = config_path()?;
    if cfg.exists() {
        return None; // migrasi sudah dilakukan / user sudah pernah pilih folder
    }
    let legacy = std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join("emas-app.db"))?;
    if !legacy.is_file() {
        return None;
    }
    let target = db_path();
    if target.exists() {
        return None; // user sudah pindah sendiri
    }
    std::fs::create_dir_all(target.parent()?).ok()?;
    std::fs::copy(&legacy, &target).ok()?;
    kunci_permission(&target);
    let _ = tulis_config(&folder_db()); // penanda: migrasi tidak diulang
    Some(format!("database lama dipindahkan ke {}", target.display()))
}

/// Kunci permission file agar hanya user ini yang bisa baca/tulis (Unix).
#[cfg(unix)]
pub fn kunci_permission(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}
#[cfg(not(unix))]
pub fn kunci_permission(_path: &std::path::Path) {}

/// Kondisi file database di disk.
#[derive(PartialEq, Clone, Copy, Debug)]
pub enum DbFile {
    /// Belum ada file: akan dibuat baru (butuh password baru).
    Baru,
    /// File SQLite polos (tanpa enkripsi): perlu migrasi ke terenkripsi.
    Polos,
    /// File terenkripsi / tidak dikenali: butuh password yang benar.
    Terenkripsi,
}

/// Deteksi kondisi file DB sebelum membuka koneksi.
pub fn deteksi_file() -> DbFile {
    let path = db_path();
    let Ok(meta) = std::fs::metadata(&path) else { return DbFile::Baru };
    if meta.len() < 16 {
        return DbFile::Baru; // file kosong/rusak dianggap baru
    }
    let mut header = [0u8; 16];
    use std::io::Read;
    if std::fs::File::open(&path)
        .and_then(|mut f| f.read_exact(&mut header).map(|_| f))
        .is_err()
    {
        return DbFile::Baru;
    }
    if &header == b"SQLite format 3\0" {
        DbFile::Polos
    } else {
        DbFile::Terenkripsi
    }
}

/// Buat DB baru terenkripsi (untuk kondisi DbFile::Baru).
pub fn buat_baru(key: &str) -> Result<Db, String> {
    let db = Db::open(key)?;
    Ok(db)
}

/// Migrasi database polos lama ke terenkripsi: baca data lama, tulis ke file
/// baru dengan password, verifikasi jumlah baris, lalu timpa file lama.
pub fn migrasi_ke_enkripsi(key: &str) -> Result<Db, String> {
    let path = db_path();
    let lama = Connection::open(&path).map_err(|e| format!("gagal buka DB lama: {e}"))?;
    let mut data: Vec<Vec<Vec<rusqlite::types::Value>>> = Vec::new();
    for q in [
        "SELECT id, tanggal, jenis, varian, jml, berat_gr, harga_beli FROM purchases",
        "SELECT nama FROM jenis",
        "SELECT date, beli_pergram, buyback_pergram FROM price_history",
    ] {
        let mut stmt = lama
            .prepare(q)
            .map_err(|e| format!("DB lama tidak valid (mungkin belum punya tabel): {e}"))?;
        let n = stmt.column_count();
        let rows = stmt
            .query_map([], |row| {
                (0..n).map(|i| row.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()
            })
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .collect();
        data.push(rows);
    }

    // verifikasi hanya tabel data; jenis adalah daftar referensi yang
    // sengaja ditambah default baru (INSERT OR IGNORE, tidak menimpa)
    let jumlah_lama: Vec<i64> = ["purchases", "price_history"]
        .iter()
        .map(|t| {
            lama.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0)).unwrap_or(-1)
        })
        .collect();

    // timpa dengan DB baru terenkripsi
    std::fs::remove_file(&path).map_err(|e| format!("gagal hapus DB lama: {e}"))?;
    let mut db = Db::open(key)?;
    {
        let conn = &mut db.conn;
        let sqls: [&str; 3] = [
            "INSERT OR IGNORE INTO purchases (id, tanggal, jenis, varian, jml, berat_gr, harga_beli) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            "INSERT OR IGNORE INTO jenis (nama) VALUES (?1)",
            "INSERT OR IGNORE INTO price_history (date, beli_pergram, buyback_pergram) VALUES (?1,?2,?3)",
        ];
        for (sql, rows) in sqls.iter().zip(data.iter()) {
            for row in rows {
                conn.execute(sql, rusqlite::params_from_iter(row.iter()))
                    .map_err(|e| format!("gagal menyalin data: {e}"))?;
            }
        }
    }
    let jumlah_baru: Vec<i64> = ["purchases", "price_history"]
        .iter()
        .map(|t| {
            db.conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0)).unwrap_or(-1)
        })
        .collect();
    if jumlah_lama != jumlah_baru {
        return Err(format!(
            "migrasi gagal verifikasi (lama {jumlah_lama:?} vs baru {jumlah_baru:?})"
        ));
    }
    kunci_permission(&path);
    Ok(db)
}

impl Db {
    /// Buka (atau buat) database terenkripsi dengan password.
    pub fn open(key: &str) -> Result<Self, String> {
        let path = db_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("gagal buat folder database: {e}"))?;
        }
        let conn = Connection::open(&path).map_err(|e| e.to_string())?;
        conn.pragma_update(None, "key", key).map_err(|e| e.to_string())?;
        // verifikasi password: sqlite_master selalu ada; key salah membuat
        // SQLCipher gagal membaca skema, sehingga prepare gagal
        conn.prepare("SELECT count(*) FROM sqlite_master")
            .map_err(|_| String::from("password salah atau file rusak"))?;
        Self::siapkan(&conn).map_err(|e| e.to_string())?;
        kunci_permission(&path);
        Ok(Self {
            conn,
            key: key.to_string(),
            path,
        })
    }

    fn siapkan(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS purchases (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                tanggal TEXT NOT NULL,
                jenis TEXT NOT NULL,
                varian TEXT NOT NULL DEFAULT '',
                berat_gr REAL NOT NULL,
                harga_beli REAL NOT NULL
            );
            CREATE TABLE IF NOT EXISTS sales (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                tanggal TEXT NOT NULL,
                berat_gr REAL NOT NULL,
                harga_jual REAL NOT NULL
            );
            CREATE TABLE IF NOT EXISTS jenis (nama TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS price_history (
                date TEXT PRIMARY KEY,
                beli_pergram REAL NOT NULL,
                buyback_pergram REAL NOT NULL
            );",
        )?;
        // migrasi database lama: tambahkan purchase_id di sales bila belum ada
        let ada_pid: bool = {
            let mut stmt = conn.prepare("PRAGMA table_info(sales)")?;
            stmt.query_map([], |row| row.get::<_, String>(1))?
                .filter_map(Result::ok)
                .any(|n| n == "purchase_id")
        };
        if !ada_pid {
            conn.execute_batch("ALTER TABLE sales ADD COLUMN purchase_id INTEGER")?;
        }
        // migrasi database lama: tambahkan kolom jml bila belum ada
        let ada_jml: bool = {
            let mut stmt = conn.prepare("PRAGMA table_info(purchases)")?;
            stmt.query_map([], |row| row.get::<_, String>(1))?
                .filter_map(Result::ok)
                .any(|n| n == "jml")
        };
        if !ada_jml {
            conn.execute_batch("ALTER TABLE purchases ADD COLUMN jml INTEGER NOT NULL DEFAULT 1")?;
            // tebak jml baris lama dari teks varian (mis. "10 gr" + total 50 gr -> 5)
            let rows: Vec<(i64, String, f64)> = {
                let mut stmt = conn.prepare("SELECT id, varian, berat_gr FROM purchases WHERE jml <= 1")?;
                stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .filter_map(Result::ok)
                    .collect()
            };
            for (id, varian, berat) in rows {
                let angka: String = varian.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
                if let Ok(per_unit) = angka.parse::<f64>() {
                    if per_unit > 0.0 {
                        let j = (berat / per_unit).round() as i64;
                        if j >= 1 {
                            conn.execute("UPDATE purchases SET jml = ? WHERE id = ?", params![j, id])?;
                        }
                    }
                }
            }
        }
        // isi daftar jenis awal bila kosong
        for j in [
            "Emas_Batangan",
            "Emas_Batangan_Gift_Series",
            "Emas_Batangan_Batik_Seri_III",
        ] {
            conn.execute("INSERT OR IGNORE INTO jenis (nama) VALUES (?)", params![j])?;
        }
        Ok(())
    }

    pub fn path(&self) -> std::path::PathBuf {
        self.path.clone()
    }

    pub fn add_purchase(&mut self, p: &Purchase) -> Result<(), rusqlite::Error> {
        self.conn.execute(
            "INSERT INTO purchases (tanggal, jenis, varian, jml, berat_gr, harga_beli) VALUES (?,?,?,?,?,?)",
            params![p.tanggal.format("%Y-%m-%d").to_string(), p.jenis, p.varian, p.jml, p.berat_gr, p.harga_beli],
        )?;
        Ok(())
    }

    pub fn update_purchase(&mut self, p: &Purchase) -> Result<(), rusqlite::Error> {
        self.conn.execute(
            "UPDATE purchases SET tanggal=?, jenis=?, varian=?, jml=?, berat_gr=?, harga_beli=? WHERE id=?",
            params![p.tanggal.format("%Y-%m-%d").to_string(), p.jenis, p.varian, p.jml, p.berat_gr, p.harga_beli, p.id],
        )?;
        Ok(())
    }

    pub fn delete_purchase(&mut self, id: i64) -> Result<(), rusqlite::Error> {
        // lepas tautan penjualan ke lot ini (biaya pokoknya jatuh ke fallback FIFO)
        self.conn.execute("UPDATE sales SET purchase_id=NULL WHERE purchase_id=?", params![id])?;
        self.conn.execute("DELETE FROM purchases WHERE id=?", params![id])?;
        Ok(())
    }

    pub fn purchases(&self) -> Vec<Purchase> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, tanggal, jenis, varian, jml, berat_gr, harga_beli FROM purchases ORDER BY tanggal")
            .unwrap();
        stmt.query_map([], |row| {
            Ok(Purchase {
                id: row.get(0)?,
                tanggal: NaiveDate::parse_from_str(&row.get::<_, String>(1)?, "%Y-%m-%d").unwrap_or_default(),
                jenis: row.get(2)?,
                varian: row.get(3)?,
                jml: row.get(4)?,
                berat_gr: row.get(5)?,
                harga_beli: row.get(6)?,
            })
        })
        .unwrap()
        .filter_map(Result::ok)
        .collect()
    }

    pub fn add_sale(&mut self, s: &Sale) -> Result<(), rusqlite::Error> {
        self.conn.execute(
            "INSERT INTO sales (tanggal, berat_gr, harga_jual, purchase_id) VALUES (?,?,?,?)",
            params![s.tanggal.format("%Y-%m-%d").to_string(), s.berat_gr, s.harga_jual, s.purchase_id],
        )?;
        Ok(())
    }

    pub fn update_sale(&mut self, s: &Sale) -> Result<(), rusqlite::Error> {
        self.conn.execute(
            "UPDATE sales SET tanggal=?, berat_gr=?, harga_jual=?, purchase_id=? WHERE id=?",
            params![s.tanggal.format("%Y-%m-%d").to_string(), s.berat_gr, s.harga_jual, s.purchase_id, s.id],
        )?;
        Ok(())
    }

    pub fn delete_sale(&mut self, id: i64) -> Result<(), rusqlite::Error> {
        self.conn.execute("DELETE FROM sales WHERE id=?", params![id])?;
        Ok(())
    }

    pub fn sales(&self) -> Vec<Sale> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, tanggal, berat_gr, harga_jual, purchase_id FROM sales ORDER BY tanggal, id")
            .unwrap();
        stmt.query_map([], |row| {
            Ok(Sale {
                id: row.get(0)?,
                tanggal: NaiveDate::parse_from_str(&row.get::<_, String>(1)?, "%Y-%m-%d").unwrap_or_default(),
                berat_gr: row.get(2)?,
                harga_jual: row.get(3)?,
                purchase_id: row.get(4)?,
            })
        })
        .unwrap()
        .filter_map(Result::ok)
        .collect()
    }

    pub fn jenis_list(&self) -> Vec<String> {
        let mut stmt = self.conn.prepare("SELECT nama FROM jenis ORDER BY rowid").unwrap();
        stmt.query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .filter_map(Result::ok)
            .collect()
    }

    pub fn add_jenis(&self, nama: &str) -> Result<(), rusqlite::Error> {
        self.conn.execute("INSERT OR IGNORE INTO jenis (nama) VALUES (?)", params![nama])?;
        Ok(())
    }

    /// Salin database ke file backup.
    pub fn backup_to(&self, dest: &str) -> Result<(), String> {
        std::fs::copy(&self.path, dest)
            .map_err(|e| format!("gagal membuat backup: {e}"))?;
        Ok(())
    }

    /// Timpa database aktif dengan file backup, lalu buka ulang koneksi.
    /// Catatan: backup terenkripsi tidak bisa divalidasi isinya tanpa password;
    /// validasi hanya format file. Password diverifikasi saat app dibuka lagi.
    pub fn restore_from(&mut self, src: &str) -> Result<(), String> {
        let meta = std::fs::metadata(src).map_err(|e| format!("file tidak bisa dibaca: {e}"))?;
        if meta.len() < 512 {
            return Err(String::from("file terlalu kecil, bukan backup emas-app yang valid"));
        }
        // ganti koneksi sementara, timpa file, buka lagi dengan password sesi ini
        self.conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        std::fs::copy(src, &self.path).map_err(|e| format!("gagal menimpa database: {e}"))?;
        let conn = Connection::open(&self.path).map_err(|e| e.to_string())?;
        conn.pragma_update(None, "key", &self.key)
            .map_err(|e| e.to_string())?;
        conn.prepare("SELECT count(*) FROM purchases")
            .map_err(|_| String::from("password sesi ini tidak cocok dengan backup (butuh restart app & password backup)"))?;
        kunci_permission(&self.path);
        self.conn = conn;
        Ok(())
    }

    /// Kosongkan semua data pembelian, penjualan & riwayat harga (daftar jenis tetap).
    pub fn reset(&self) -> Result<(), rusqlite::Error> {
        self.conn.execute("DELETE FROM purchases", [])?;
        self.conn.execute("DELETE FROM sales", [])?;
        self.conn.execute("DELETE FROM price_history", [])?;
        Ok(())
    }

    pub fn save_price(&self, date: NaiveDate, beli: f64, buyback: f64) {
        let _ = self.conn.execute(
            "INSERT OR REPLACE INTO price_history (date, beli_pergram, buyback_pergram) VALUES (?,?,?)",
            params![date.format("%Y-%m-%d").to_string(), beli, buyback],
        );
    }

    pub fn prices(&self) -> Vec<PricePoint> {
        let mut stmt = self
            .conn
            .prepare("SELECT date, beli_pergram, buyback_pergram FROM price_history ORDER BY date")
            .unwrap();
        stmt.query_map([], |row| {
            Ok(PricePoint {
                date: NaiveDate::parse_from_str(&row.get::<_, String>(0)?, "%Y-%m-%d").unwrap_or_default(),
                beli_pergram: row.get(1)?,
                buyback_pergram: row.get(2)?,
            })
        })
        .unwrap()
        .filter_map(Result::ok)
        .collect()
    }
}#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn migrasi_lokasi_dari_home() {
        let _lock = crate::TEST_HOME_LOCK.lock().unwrap();
        let tmp = std::env::temp_dir().join("emas-app-test-migrasi");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        unsafe { std::env::set_var("HOME", &tmp) };

        // DB lama di home folder (file polos berisi byte acak)
        let lama = tmp.join("emas-app.db");
        std::fs::write(&lama, b"isi database lama").unwrap();

        // migrasi pertama: sukses, file tujuan disalin, config ditulis
        let pesan = migrasi_lokasi();
        assert!(pesan.is_some());
        let tujuan = db_path();
        assert_eq!(std::fs::read(&tujuan).unwrap(), b"isi database lama");
        assert!(tmp.join(".config").join("RaksaEmas").join("config").is_file());
        // file lama tidak dihapus
        assert!(lama.is_file());

        // migrasi kedua: tidak terulang (config sudah ada)
        assert!(migrasi_lokasi().is_none());

        // folder pilihan user dihormati
        let folder_lain = tmp.join("folder-ku");
        std::fs::create_dir_all(&folder_lain).unwrap();
        tulis_config(&folder_lain).unwrap();
        assert_eq!(folder_db(), folder_lain);
        assert_eq!(db_path(), folder_lain.join(NAMA_DB));

        // folder config hilang -> fallback default, tanpa panic
        std::fs::remove_dir_all(&folder_lain).unwrap();
        assert!(folder_config_hilang());
        assert_eq!(folder_db(), folder_default().unwrap());
    }

    #[test]
    fn backup_reset_restore() {
        let _lock = crate::TEST_HOME_LOCK.lock().unwrap();
        let tmp = std::env::temp_dir().join("emas-app-test-db2");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        unsafe { std::env::set_var("HOME", &tmp) };

        let mut db = Db::open("test-password-123").unwrap();
        db.add_purchase(&Purchase {
            id: 0,
            tanggal: NaiveDate::from_ymd_opt(2024, 1, 2).unwrap(),
            jenis: "Emas_Batangan".into(),
            varian: "10 gr".into(),
            jml: 5,
            berat_gr: 50.0,
            harga_beli: 53_925_000.0,
        })
        .unwrap();
        db.save_price(NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(), 2_521_288.0, 2_371_000.0);
        db.add_sale(&Sale {
            id: 0,
            tanggal: NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            berat_gr: 10.0,
            harga_jual: 23_000_000.0,
            purchase_id: Some(1),
        })
        .unwrap();
        assert_eq!(db.purchases().len(), 1);
        assert_eq!(db.prices().len(), 1);
        assert_eq!(db.sales().len(), 1);

        // backup
        let backup = tmp.join("backup.db");
        db.backup_to(backup.to_str().unwrap()).unwrap();

        // reset -> kosong
        db.reset().unwrap();
        assert!(db.purchases().is_empty());
        assert!(db.prices().is_empty());
        assert!(db.sales().is_empty());

        // pulihkan dari backup -> data kembali
        db.restore_from(backup.to_str().unwrap()).unwrap();
        assert_eq!(db.purchases().len(), 1);
        assert_eq!(db.prices().len(), 1);
        assert_eq!(db.purchases()[0].jml, 5);
        assert_eq!(db.sales().len(), 1);

        // restore dari file bukan backup -> ditolak
        let sampah = tmp.join("sampah.txt");
        std::fs::write(&sampah, b"bukan database").unwrap();
        assert!(db.restore_from(sampah.to_str().unwrap()).is_err());
    }
}#[cfg(test)]
mod tests_enkripsi {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn enkripsi_dan_migrasi() {
        let _lock = crate::TEST_HOME_LOCK.lock().unwrap();
        let tmp = std::env::temp_dir().join("emas-app-test-enkripsi");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        unsafe { std::env::set_var("HOME", &tmp) };

        // 1. buat DB POLOS manual (seperti versi lama)
        let path = db_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE purchases (id INTEGER PRIMARY KEY AUTOINCREMENT, tanggal TEXT NOT NULL, jenis TEXT NOT NULL, varian TEXT NOT NULL DEFAULT '', berat_gr REAL NOT NULL, harga_beli REAL NOT NULL, jml INTEGER NOT NULL DEFAULT 1);
             CREATE TABLE jenis (nama TEXT PRIMARY KEY);
             CREATE TABLE price_history (date TEXT PRIMARY KEY, beli_pergram REAL NOT NULL, buyback_pergram REAL NOT NULL);
             INSERT INTO purchases (tanggal, jenis, varian, berat_gr, harga_beli) VALUES ('2024-01-02','Emas_Batangan','10 gr',50,53925000);",
        ).unwrap();
        drop(c);
        assert_eq!(deteksi_file(), DbFile::Polos);

        // 2. migrasi ke terenkripsi
        let db = migrasi_ke_enkripsi("rahasia-123").unwrap();
        assert_eq!(db.purchases().len(), 1);
        assert_eq!(db.purchases()[0].harga_beli, 53_925_000.0);
        assert_eq!(deteksi_file(), DbFile::Terenkripsi);

        // 3. file tidak bisa dibaca SQLite polos lagi
        let cek = Connection::open(&path);
        assert!(
            cek.and_then(|c| c.execute_batch("SELECT 1").map(|_| ())).is_err(),
            "file seharusnya sudah terenkripsi"
        );

        // 4. password salah ditolak
        assert!(Db::open("password-salah").is_err());
        // password benar diterima
        assert!(Db::open("rahasia-123").is_ok());
    }

    #[test]
    fn db_baru_dan_permintaan_key() {
        let _lock = crate::TEST_HOME_LOCK.lock().unwrap();
        let tmp = std::env::temp_dir().join("emas-app-test-enkripsi2");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        unsafe { std::env::set_var("HOME", &tmp) };

        assert_eq!(deteksi_file(), DbFile::Baru);
        let db = buat_baru("kunci-kuat").unwrap();
        db.save_price(chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(), 1.0, 2.0);
        assert_eq!(db.prices().len(), 1);
        assert_eq!(deteksi_file(), DbFile::Terenkripsi);
        assert!(Db::open("salah").is_err());
    }
}