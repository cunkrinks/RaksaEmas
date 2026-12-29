//! Impor data dari file Excel lama (antam.xlsx)
use crate::db::{Db, Purchase};
use calamine::{open_workbook_auto, Data, Reader};
use chrono::NaiveDate;

fn cell_date(c: &Data) -> Option<NaiveDate> {
    match c {
        Data::DateTime(d) => d.as_datetime().map(|dt| dt.date()),
        Data::DateTimeIso(s) => NaiveDate::parse_from_str(&s[..10.min(s.len())], "%Y-%m-%d").ok(),
        Data::Float(f) => {
            // serial Excel: hari sejak 1899-12-30
            NaiveDate::from_ymd_opt(1899, 12, 30)?.checked_add_days(chrono::Days::new(*f as u64))
        }
        Data::String(s) => NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok(),
        _ => None,
    }
}

fn cell_f64(c: &Data) -> Option<f64> {
    match c {
        Data::Float(f) => Some(*f),
        Data::Int(i) => Some(*i as f64),
        Data::String(s) => s.replace('.', "").replace(',', "").trim().parse().ok(),
        _ => None,
    }
}

fn cell_str(c: &Data) -> Option<String> {
    match c {
        Data::String(s) => Some(s.trim().to_string()),
        Data::Float(f) => Some(format!("{f}")),
        _ => None,
    }
}

fn col(row: &[Data], i: usize) -> Option<Data> {
    row.get(i).cloned()
}

/// Impor inventaris (sheet "Inventory", kolom I..O) dan riwayat harga
/// (sheet "Harga History": date, buyback, beli) dari antam.xlsx.
pub fn import_xlsx(path: &str, db: &mut Db) -> Result<String, String> {
    let mut wb = open_workbook_auto(path).map_err(|e| format!("gagal buka file: {e}"))?;

    let mut purchases = 0;
    if let Ok(sheet) = wb.worksheet_range("Inventory") {
        for row in sheet.rows() {
            // kolom 0-based: I=8 tanggal, J=9 jenis, K=10 varian, L=11 jml,
            // M=12 harga satuan, N=13 total, O=14 total berat
            let Some(tanggal) = col(row, 8).as_ref().and_then(|c| cell_date(c)) else { continue };
            let Some(jenis) = col(row, 9).as_ref().and_then(|c| cell_str(c)) else { continue };
            if jenis.is_empty() || jenis.eq_ignore_ascii_case("Totals") {
                continue;
            }
            let varian = col(row, 10)
                .as_ref()
                .and_then(|c| cell_str(c))
                .map(|v| if v.ends_with("gr") { v } else { format!("{v} gr") })
                .unwrap_or_default();
            let jml = col(row, 11)
                .as_ref()
                .and_then(|c| cell_f64(c))
                .filter(|n| *n >= 1.0)
                .map(|n| n as i64)
                .unwrap_or(1);
            let berat = col(row, 14).as_ref().and_then(|c| cell_f64(c));
            let total = col(row, 13).as_ref().and_then(|c| cell_f64(c));
            let (Some(berat), Some(total)) = (berat, total) else { continue };
            if total <= 0.0 {
                continue;
            }
            let _ = db.add_purchase(&Purchase {
                id: 0,
                tanggal,
                jenis,
                varian,
                jml,
                berat_gr: berat,
                harga_beli: total,
            });
            purchases += 1;
        }
    }

    let mut prices = 0;
    if let Ok(sheet) = wb.worksheet_range("Harga History") {
        for row in sheet.rows().skip(1) {
            let (Some(date), Some(buyback), Some(beli)) = (
                col(row, 0).as_ref().and_then(|c| cell_date(c)),
                col(row, 1).as_ref().and_then(|c| cell_f64(c)),
                col(row, 2).as_ref().and_then(|c| cell_f64(c)),
            ) else { continue };
            db.save_price(date, beli, buyback);
            prices += 1;
        }
    }

    if purchases == 0 && prices == 0 {
        return Err("tidak ada data yang cocok ditemukan di file ini".into());
    }
    Ok(format!("Impor selesai: {purchases} pembelian, {prices} hari riwayat harga."))
}#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_antam_xlsx() {
        // kunci bersama: test lain mengubah HOME juga
        let _lock = crate::TEST_HOME_LOCK.lock().unwrap();
        // pakai HOME sementara supaya tidak menyentuh database asli
        let tmp = std::env::temp_dir().join("emas-app-test-home");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        unsafe { std::env::set_var("HOME", &tmp) };

        let mut db = Db::open("test-password-123").unwrap();
        let msg = import_xlsx("../antam.xlsx", &mut db).unwrap();
        println!("{msg}");

        let purchases = db.purchases();
        assert_eq!(purchases.len(), 8, "harus ada 8 pembelian dari sheet Inventory");
        assert!((purchases.iter().map(|p| p.berat_gr).sum::<f64>() - 180.0).abs() < 0.01);
        assert!((purchases.iter().map(|p| p.harga_beli).sum::<f64>() - 180_902_980.0).abs() < 1.0);
        // JML dari Excel: 1,1,1,1,1,1,5,1 = 12 (baris 2024-01-02 beli 5 x 10 gr)
        assert_eq!(purchases.iter().map(|p| p.jml).sum::<i64>(), 12);
        let baris_5x10 = purchases.iter().find(|p| p.tanggal.format("%Y-%m-%d").to_string() == "2024-01-02").unwrap();
        assert_eq!(baris_5x10.jml, 5);
        assert!((baris_5x10.berat_gr - 50.0).abs() < 0.01);

        let prices = db.prices();
        assert!(prices.len() > 200, "riwayat harga harus terimpor, dapat {}", prices.len());
    }
}