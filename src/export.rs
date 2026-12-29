//! Ekspor laporan (pembelian, penjualan, riwayat harga) ke .xlsx — pure Rust.
use crate::db::{PricePoint, Purchase, Sale};
use rust_xlsxwriter::{Format, Workbook, XlsxError};

fn tgl(d: chrono::NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Tulis laporan lengkap ke `path`. `biaya_jual` = biaya pokok FIFO per penjualan
/// (sejajar dengan `sales`). Mengembalikan pesan sukses.
pub fn write_xlsx(
    path: &str,
    purchases: &[Purchase],
    sales: &[Sale],
    biaya_jual: &[f64],
    prices: &[PricePoint],
) -> Result<String, String> {
    let build = || -> Result<(), XlsxError> {
        let mut wb = Workbook::new();
        let bold = Format::new().set_bold();
        let rupiah = Format::new().set_num_format("#,##0");

        // ---- Ringkasan ----
        let ws = wb.add_worksheet();
        ws.set_name("Ringkasan")?;
        ws.write_with_format(0, 0, "Laporan RaksaEmas", &bold)?;
        ws.write(1, 0, "Dicetak")?;
        ws.write(1, 1, chrono::Local::now().format("%Y-%m-%d %H:%M").to_string())?;
        let total_beli: f64 = purchases.iter().map(|p| p.harga_beli).sum();
        let total_berat: f64 = purchases.iter().map(|p| p.berat_gr).sum();
        let total_jual: f64 = sales.iter().map(|s| s.harga_jual).sum();
        let realized: f64 = sales
            .iter()
            .zip(biaya_jual)
            .map(|(s, c)| s.harga_jual - c)
            .sum();
        ws.write(3, 0, "Total pembelian")?;
        ws.write_with_format(3, 1, total_beli, &rupiah)?;
        ws.write(4, 0, "Total berat pembelian (gr)")?;
        ws.write(4, 1, total_berat)?;
        ws.write(5, 0, "Total penjualan (gr)")?;
        ws.write(5, 1, sales.iter().map(|s| s.berat_gr).sum::<f64>())?;
        ws.write(6, 0, "Total uang diterima")?;
        ws.write_with_format(6, 1, total_jual, &rupiah)?;
        ws.write(7, 0, "Laba terealisasi (FIFO)")?;
        ws.write_with_format(7, 1, realized, &rupiah)?;
        ws.set_column_width(0, 30)?;
        ws.set_column_width(1, 18)?;

        // ---- Pembelian ----
        let ws = wb.add_worksheet();
        ws.set_name("Pembelian")?;
        let judul = ["Tanggal", "Jenis", "Varian", "Jml", "Berat (gr)", "Harga Beli", "Beli/gr"];
        for (c, t) in judul.iter().enumerate() {
            ws.write_with_format(0, c as u16, *t, &bold)?;
        }
        for (r, p) in purchases.iter().enumerate() {
            let r = r as u32 + 1;
            ws.write(r, 0, tgl(p.tanggal))?;
            ws.write(r, 1, &p.jenis)?;
            ws.write(r, 2, &p.varian)?;
            ws.write(r, 3, p.jml)?;
            ws.write(r, 4, p.berat_gr)?;
            ws.write_with_format(r, 5, p.harga_beli, &rupiah)?;
            ws.write_with_format(r, 6, p.harga_beli / p.berat_gr, &rupiah)?;
        }
        for (c, w) in [12.0, 28.0, 24.0, 6.0, 10.0, 16.0, 14.0].into_iter().enumerate() {
            ws.set_column_width(c as u16, w)?;
        }

        // ---- Penjualan ----
        let ws = wb.add_worksheet();
        ws.set_name("Penjualan")?;
        let judul = ["Tanggal", "Berat (gr)", "Harga Jual", "Jual/gr", "Biaya Pokok (FIFO)", "Laba/Rugi"];
        for (c, t) in judul.iter().enumerate() {
            ws.write_with_format(0, c as u16, *t, &bold)?;
        }
        for (r, (s, c)) in sales.iter().zip(biaya_jual).enumerate() {
            let r = r as u32 + 1;
            ws.write(r, 0, tgl(s.tanggal))?;
            ws.write(r, 1, s.berat_gr)?;
            ws.write_with_format(r, 2, s.harga_jual, &rupiah)?;
            ws.write_with_format(r, 3, s.harga_jual / s.berat_gr, &rupiah)?;
            ws.write_with_format(r, 4, *c, &rupiah)?;
            ws.write_with_format(r, 5, s.harga_jual - *c, &rupiah)?;
        }
        for (c, w) in [12.0, 10.0, 16.0, 14.0, 18.0, 16.0].into_iter().enumerate() {
            ws.set_column_width(c as u16, w)?;
        }

        // ---- Harga ----
        let ws = wb.add_worksheet();
        ws.set_name("Harga")?;
        let judul = ["Tanggal", "Beli/gr", "Buyback/gr"];
        for (c, t) in judul.iter().enumerate() {
            ws.write_with_format(0, c as u16, *t, &bold)?;
        }
        for (r, p) in prices.iter().enumerate() {
            let r = r as u32 + 1;
            ws.write(r, 0, tgl(p.date))?;
            ws.write_with_format(r, 1, p.beli_pergram, &rupiah)?;
            ws.write_with_format(r, 2, p.buyback_pergram, &rupiah)?;
        }
        for (c, w) in [12.0, 14.0, 14.0].into_iter().enumerate() {
            ws.set_column_width(c as u16, w)?;
        }

        wb.save(path)?;
        Ok(())
    };
    build().map_err(|e| e.to_string())?;
    Ok(format!("Laporan tersimpan: {path}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn tulis_dan_baca_kembali() {
        let tmp = std::env::temp_dir().join("raksaemas-export-test.xlsx");
        let purchases = vec![Purchase {
            id: 1,
            tanggal: NaiveDate::from_ymd_opt(2024, 1, 2).unwrap(),
            jenis: "Emas_Batangan".into(),
            varian: "10 gr".into(),
            jml: 5,
            berat_gr: 50.0,
            harga_beli: 53_925_000.0,
        }];
        let sales = vec![Sale {
            id: 1,
            tanggal: NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            berat_gr: 10.0,
            harga_jual: 23_000_000.0,
            purchase_id: Some(1),
        }];
        let biaya = vec![10_785_000.0];
        let prices = vec![PricePoint {
            date: NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
            beli_pergram: 2_521_288.0,
            buyback_pergram: 2_371_000.0,
        }];

        let msg = write_xlsx(tmp.to_str().unwrap(), &purchases, &sales, &biaya, &prices).unwrap();
        assert!(msg.contains("tersimpan"));
        assert!(tmp.exists());

        // baca kembali dengan calamine (dependency yang sudah ada)
        use calamine::{Data, Reader, open_workbook_auto};
        let sel = |r: &calamine::Range<Data>, row: usize, col: usize| -> String {
            match r.get((row, col)).unwrap() {
                Data::String(s) => s.clone(),
                other => format!("{other:?}"),
            }
        };
        let mut book = open_workbook_auto(&tmp).unwrap();
        let rows = book.worksheet_range("Pembelian").unwrap();
        assert_eq!(&sel(&rows, 0, 0), "Tanggal");
        assert_eq!(&sel(&rows, 1, 0), "2024-01-02");
        let jual = book.worksheet_range("Penjualan").unwrap();
        assert_eq!(&sel(&jual, 0, 5), "Laba/Rugi");
        let _ = std::fs::remove_file(&tmp);
    }
}
