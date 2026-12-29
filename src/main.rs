mod db;
mod excel;
mod export;
mod scraper;

use chrono::{Local, NaiveDate};
use db::{Db, DbFile, PricePoint, Purchase, Sale};
use eframe::egui;
use egui_extras::{Column, DatePickerButton, TableBuilder};
use scraper::ScrapedPrices;

/// PPN emas 0,25% (sesuai Excel: harga + pajak = dasar x 1,0025)
const PAJAK: f64 = 0.0025;
const ZAKAT: f64 = 0.025;

fn idr(v: f64) -> String {
    let neg = v < 0.0;
    let s = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    let out: String = out.chars().rev().collect();
    if neg { format!("-Rp {out}") } else { format!("Rp {out}") }
}

const BATAS_PAJAK: f64 = 10_000_000.0;
const PAJAK_JUAL: f64 = 0.015; // 1,5% PPN jual jika total ≥ Rp 10 juta
const ADMIN_JUAL: f64 = 10_000.0;

/// Harga jual bersih: berat × buyback/gram, dikurangi pajak 1,5% (jika ≥ Rp 10 jt)
/// dan biaya admin Rp 10.000.
fn jual_bersih(berat_gr: f64, buyback_per_gram: f64) -> f64 {
    let gross = berat_gr * buyback_per_gram;
    let pajak = if gross >= BATAS_PAJAK { gross * PAJAK_JUAL } else { 0.0 };
    gross - pajak - ADMIN_JUAL
}

/// Angka tanpa desimal nol berlebih: 25 -> "25", 0.5 -> "0.5"
fn fmt_num(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn berat_label(w: f64) -> String {
    format!("{} gr", fmt_num(w))
}

const BULAN_ID: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
];

/// Tanggal dalam format Indonesia pendek: "29 Des 2026"
fn tgl_id(d: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    format!("{} {} {}", d.day(), BULAN_ID[d.month0() as usize], d.year())
}

struct FormState {
    id: Option<i64>,
    tanggal: jiff::civil::Date,
    jenis_idx: usize,
    varian: String,
    jml: String,
    berat: String, // berat per buah (gr)
    harga: String,
    adding_jenis: bool,
    new_jenis: String,
    error: String,
}

struct SaleFormState {
    id: Option<i64>,
    tanggal: jiff::civil::Date,
    /// indeks lot pembelian asal (wajib pilih)
    lot: Option<usize>,
    /// jumlah buah yang dijual (total berat = jml × berat per buah lot)
    jml: String,
    harga: String, // uang diterima, diformat rupiah (titik ribuan)
    error: String,
}

/// Format live angka menjadi rupiah: "23000000" -> "23.000.000"
fn format_rupiah_live(s: &mut String) {
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        s.clear();
        return;
    }
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        // sisipkan titik sebelum karakter yang menyisakan kelipatan-3 digit di kanannya
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    *s = out;
}

/// Sisa berat per lot pembelian + biaya pokok per penjualan.
/// Penjualan yang tertaut lot (purchase_id) mengambil dari lot itu dengan
/// harga pokok lot tersebut; penjualan tanpa tautan (lama) memakan sisa stok
/// secara FIFO (lot tertua dulu). Sisa di-clamp ≥ 0; oversold = true bila
/// ada penjualan melebihi yang tersedia.
fn alokasi_penjualan(purchases: &[Purchase], sales: &[Sale]) -> (Vec<f64>, Vec<f64>, bool) {
    let idx_lot = |pid: i64| purchases.iter().position(|p| p.id == pid);
    let mut sisa: Vec<f64> = purchases.iter().map(|p| p.berat_gr).collect();
    let mut oversold = false;

    // tahap 1: kurangi lot tertaut lebih dulu
    for s in sales.iter().filter(|s| s.purchase_id.is_some()) {
        if let Some(i) = s.purchase_id.and_then(idx_lot) {
            sisa[i] -= s.berat_gr;
            if sisa[i] < -1e-9 {
                oversold = true;
                sisa[i] = 0.0;
            }
        }
    }

    let mut biaya = Vec::with_capacity(sales.len());
    for s in sales {
        let cost = match s.purchase_id.and_then(idx_lot) {
            Some(i) => s.berat_gr * purchases[i].harga_beli / purchases[i].berat_gr,
            None => {
                // fallback FIFO atas sisa stok
                let mut butuh = s.berat_gr;
                let mut cost = 0.0;
                for (i, p) in purchases.iter().enumerate() {
                    if butuh <= 1e-9 {
                        break;
                    }
                    let ambil = sisa[i].min(butuh);
                    cost += ambil * p.harga_beli / p.berat_gr;
                    sisa[i] -= ambil;
                    butuh -= ambil;
                }
                if butuh > 1e-9 {
                    oversold = true;
                }
                cost
            }
        };
        biaya.push(cost);
    }
    (sisa, biaya, oversold)
}

enum FetchState {
    Idle,
    Fetching,
    Done,
    Err,
}

/// Layar buka password sebelum DB bisa diakses.
enum Layar {
    Auth,
    Utama,
}

struct App {
    layar: Layar,
    db: Option<Db>,
    /// kondisi file DB saat startup: Baru | Polos | Terenkripsi
    kondisi: DbFile,
    password: String,
    password2: String,
    auth_error: String,
    tab: usize,
    prev_tab: usize,
    jenis_list: Vec<String>,
    prices: Option<ScrapedPrices>,
    fetch_state: FetchState,
    fetch_rx: Option<std::sync::mpsc::Receiver<Result<ScrapedPrices, String>>>,
    last_fetch: Option<std::time::Instant>,
    status: String,
    form: Option<FormState>,
    sale_form: Option<SaleFormState>,
    show_about: bool,
    confirm_delete: Option<i64>,
    confirm_delete_sale: Option<i64>,
    confirm_reset: bool,
    pending_restore: Option<String>,
    /// pesan migrasi lokasi DB dari home folder (ditampilkan sekali setelah auth)
    migrasi_pesan: Option<String>,
}

impl App {
    /// Mulai dengan layar auth; DB baru dibuka setelah password benar.
    fn baru() -> Self {
        let migrasi = db::migrasi_lokasi();
        let kondisi = db::deteksi_file();
        let mut status = String::new();
        if db::folder_config_hilang() {
            status.push_str("⚠ folder database dari config tidak bisa diakses; pakai folder default. ");
        }
        status.push_str(&format!("Database: {}", db::db_path().display()));
        Self {
            layar: Layar::Auth,
            db: None,
            kondisi,
            password: String::new(),
            password2: String::new(),
            auth_error: String::new(),
            tab: 0,
            prev_tab: 0,
            jenis_list: Vec::new(),
            prices: None,
            fetch_state: FetchState::Idle,
            fetch_rx: None,
            last_fetch: None,
            status,
            form: None,
            sale_form: None,
            show_about: false,
            confirm_delete: None,
            confirm_delete_sale: None,
            confirm_reset: false,
            pending_restore: None,
            migrasi_pesan: migrasi,
        }
    }

    /// Coba buka/migrasi DB dengan password yang diinput; pindah ke layar utama jika sukses.
    fn coba_auth(&mut self) {
        self.auth_error.clear();
        let hasil = match self.kondisi {
            DbFile::Baru => {
                if self.password.chars().count() < 8 {
                    self.auth_error = "password minimal 8 karakter".into();
                    return;
                }
                if self.password != self.password2 {
                    self.auth_error = "konfirmasi password tidak sama".into();
                    return;
                }
                db::buat_baru(&self.password)
            }
            DbFile::Polos => {
                if self.password.chars().count() < 8 {
                    self.auth_error = "password minimal 8 karakter".into();
                    return;
                }
                if self.password != self.password2 {
                    self.auth_error = "konfirmasi password tidak sama".into();
                    return;
                }
                db::migrasi_ke_enkripsi(&self.password)
            }
            DbFile::Terenkripsi => Db::open(&self.password),
        };
        match hasil {
            Ok(db) => {
                self.jenis_list = db.jenis_list();
                self.db = Some(db);
                self.layar = Layar::Utama;
                let ket = match self.kondisi {
                    DbFile::Baru => "Selamat datang di RaksaEmas!",
                    DbFile::Polos => "Selamat datang di RaksaEmas! Data lama aman.",
                    DbFile::Terenkripsi => "Selamat datang kembali!",
                };
                self.status = ket.into();
                if let Some(m) = self.migrasi_pesan.take() {
                    let s = std::mem::take(&mut self.status);
                    self.status = format!("{m}. {s}");
                }
                self.password.clear();
                self.password2.clear();
            }
            Err(e) => {
                self.auth_error = e;
            }
        }
    }

    /// Ganti folder database: salin file yang aktif ke folder baru + simpan config.
    /// Lokasi baru berlaku setelah restart aplikasi; file lama dibiarkan apa adanya.
    fn ganti_folder_db(&mut self, folder: std::path::PathBuf) {
        let tujuan = folder.join(db::NAMA_DB);
        if tujuan.exists() {
            self.status = "⚠ sudah ada database di folder itu; pilih folder lain.".into();
            return;
        }
        if std::fs::create_dir_all(&folder).is_err() {
            self.status = "⚠ folder tidak bisa diakses/dibuat.".into();
            return;
        }
        let lama = db::db_path();
        if lama.exists() && std::fs::copy(&lama, &tujuan).is_err() {
            self.status = "⚠ gagal menyalin database.".into();
            return;
        }
        db::kunci_permission(&tujuan);
        match db::tulis_config(&folder) {
            Ok(()) => self.status = format!("folder database diubah ke {}. Restart aplikasi untuk memakai lokasi baru.", folder.display()),
            Err(e) => self.status = format!("⚠ {e}"),
        }
    }

    fn db(&self) -> &Db {
        self.db.as_ref().expect("DB belum dibuka")
    }

    fn db_mut(&mut self) -> &mut Db {
        self.db.as_mut().expect("DB belum dibuka")
    }

    fn start_fetch(&mut self) {
        if matches!(self.fetch_state, FetchState::Fetching) {
            return;
        }
        self.fetch_state = FetchState::Fetching;
        let (tx, rx) = std::sync::mpsc::channel();
        self.fetch_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(scraper::fetch());
        });
    }

    /// harga buyback/gram terbaru + tanggal sumbernya
    /// (hasil scrape sesi ini dianggap hari ini, kalau tidak ada pakai history)
    fn buyback_now(&self) -> Option<(f64, chrono::NaiveDate)> {
        if let Some(p) = &self.prices {
            return Some((p.buyback_per_gram, Local::now().date_naive()));
        }
        self.db()
            .prices()
            .last()
            .map(|p| (p.buyback_pergram, p.date))
    }

    fn check_fetch(&mut self) {
        // terima hasil scrape kalau sudah selesai
        if let Some(rx) = &self.fetch_rx {
            if let Ok(res) = rx.try_recv() {
                self.fetch_rx = None;
                match res {
                    Ok(p) => {
                        self.status = format!("Harga diupdate (Antam: {}).", p.antam_updated);
                        self.prices = Some(p);
                        self.last_fetch = Some(std::time::Instant::now());
                        self.fetch_state = FetchState::Done;
                    }
                    Err(e) => {
                        self.status = format!("Gagal ambil harga: {e}");
                        self.fetch_state = FetchState::Err;
                    }
                }
            }
        }

    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // layar auth sebelum DB terbuka
        if matches!(self.layar, Layar::Auth) {
            self.ui_auth(ui);
            return;
        }

        self.check_fetch();

        // auto-refresh saat tab "Harga Hari Ini" dibuka (maks. sekali per jam)
        if self.tab != self.prev_tab {
            self.prev_tab = self.tab;
            if self.tab == 2 {
                let perlu = match self.last_fetch {
                    None => true,
                    Some(t) => t.elapsed().as_secs() >= 3600,
                };
                if perlu {
                    self.start_fetch();
                }
            }
        }

        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, 0, "📦 Inventaris");
                ui.selectable_value(&mut self.tab, 1, "💸 Penjualan");
                ui.selectable_value(&mut self.tab, 2, "💰 Harga Hari Ini");
                ui.selectable_value(&mut self.tab, 3, "📈 Riwayat Harga");
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(&self.status).small().weak());
                    if ui.button("ℹ️").on_hover_text("Tentang aplikasi").clicked() {
                        self.show_about = true;
                    }
                });
            });
        });

        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            0 => self.ui_inventaris(ui),
            1 => self.ui_penjualan(ui),
            2 => self.ui_harga_hari_ini(ui),
            _ => self.ui_riwayat(ui),
        });

        // modal "Tentang" (About)
        if self.show_about {
            let ctx = ui.ctx().clone();
            let db_path = self.db().path().display().to_string();
            let mut open = true;
            let mut tutup = false;
            egui::Window::new("ℹ️ Tentang RaksaEmas")
                .open(&mut open)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .resizable(false)
                .collapsible(false)
                .default_width(440.0)
                .show(&ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading("RaksaEmas");
                        ui.colored_label(egui::Color32::GRAY, format!("v{}", env!("CARGO_PKG_VERSION")));
                    });
                    ui.add_space(6.0);
                    ui.label("Aplikasi desktop untuk mencatat pembelian emas Antam, memantau harga, serta menghitung profit, return, dan zakat.");
                    ui.add_space(8.0);
                    ui.strong("🔒 Privasi & keamanan");
                    ui.label("• Semua data tersimpan lokal di komputermu, terenkripsi SQLCipher (AES-256) dengan password yang kamu buat.");
                    ui.label("• Tidak ada data yang dikirim ke mana pun; koneksi internet hanya untuk mengambil harga emas dari harga-emas.org.");
                    ui.label("• Lupa password = data tidak bisa dipulihkan. Simpan password di tempat aman.");
                    ui.add_space(8.0);
                    ui.strong("ℹ️ Teknis");
                    ui.label(format!("Dibuat dengan Rust + egui. Database: {db_path}"));
                    if ui
                        .button("📁 Ubah folder database...")
                        .on_hover_text("Pindahkan file database ke folder lain, lalu restart aplikasi")
                        .clicked()
                    {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            self.ganti_folder_db(folder);
                        }
                    }
                    ui.label("Icon: batangan emas + grafik hijau (AI-generated).");
                    ui.label("Lisensi: MIT — lihat file LICENSE di repo.");
                    ui.add_space(4.0);
                    ui.colored_label(egui::Color32::GRAY, "© 2026 cunkrink");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Tutup").clicked() {
                            tutup = true;
                        }
                    });
                });
            if !open || tutup {
                self.show_about = false;
            }
        }
    }
}

impl App {
    fn ui_auth(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.centered_and_justified(|ui| {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| {
                    ui.heading("🔒 RaksaEmas");
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("Catatan investasi emas Antam").weak());
                    ui.add_space(16.0);
                    match self.kondisi {
                        DbFile::Baru => {
                            ui.label("Selamat datang! Buat password app:");
                            let mut pw = self.password.clone();
                            if ui.add(egui::TextEdit::singleline(&mut pw).password(true).desired_width(220.0)).changed() {
                                self.password = pw;
                            }
                            ui.add_space(6.0);
                            let mut pw2 = self.password2.clone();
                            if ui.add(egui::TextEdit::singleline(&mut pw2).password(true).desired_width(220.0)).changed() {
                                self.password2 = pw2;
                            }
                            ui.add_space(4.0);
                            ui.colored_label(egui::Color32::GOLD, "⚠ Jika lupa password, data tidak bisa dipulihkan!");
                        }
                        DbFile::Polos => {
                            ui.label("Versi lama terdeteksi. Buat password app untuk melanjutkan:");
                            let mut pw = self.password.clone();
                            if ui.add(egui::TextEdit::singleline(&mut pw).password(true).desired_width(220.0)).changed() {
                                self.password = pw;
                            }
                            ui.add_space(6.0);
                            let mut pw2 = self.password2.clone();
                            if ui.add(egui::TextEdit::singleline(&mut pw2).password(true).desired_width(220.0)).changed() {
                                self.password2 = pw2;
                            }
                        }
                        DbFile::Terenkripsi => {
                            ui.label("Masukkan password app:");
                            let mut pw = self.password.clone();
                            if ui.add(egui::TextEdit::singleline(&mut pw).password(true).desired_width(220.0)).changed() {
                                self.password = pw;
                            }
                        }
                    }
                    ui.add_space(12.0);
                    if ui.button(if matches!(self.kondisi, DbFile::Terenkripsi) { "🔓 Buka" } else { "🔐 Buat & Buka" }).clicked() {
                        self.coba_auth();
                    }
                    if !self.auth_error.is_empty() {
                        ui.add_space(8.0);
                        ui.colored_label(egui::Color32::RED, &self.auth_error);
                    }
                });
            });
        });
    }

    fn ui_inventaris(&mut self, ui: &mut egui::Ui) {
        let purchases = self.db().purchases();
        let (buyback, tgl_harga) = match self.buyback_now() {
            Some((b, t)) => (Some(b), Some(t)),
            None => (None, None),
        };

        let sales = self.db().sales();
        let (sisa, biaya_jual, oversold) = alokasi_penjualan(&purchases, &sales);
        let realized: f64 = sales.iter().zip(&biaya_jual).map(|(s, c)| s.harga_jual - c).sum();

        // ringkasan (nilai aset memakai berat SETELAH dikurangi penjualan)
        let total_beli: f64 = purchases.iter().map(|p| p.harga_beli).sum();
        let total_berat: f64 = purchases.iter().map(|p| p.berat_gr).sum();
        let total_aset: f64 = buyback
            .map(|b| purchases.iter().zip(&sisa).map(|(_, s)| jual_bersih(*s, b)).sum())
            .unwrap_or(0.0);
        let profit = total_aset + realized - total_beli;
        let ret = if total_beli > 0.0 { (total_aset + realized) / total_beli } else { 0.0 };
        // aset yang sudah masuk haul (sisa pembelian berumur ≥ 1 tahun)
        let hari_ini = Local::now().date_naive();
        let aset_haul: f64 = buyback
            .map(|b| {
                purchases
                    .iter()
                    .zip(&sisa)
                    .filter(|(p, _)| (hari_ini - p.tanggal).num_days() >= 365)
                    .map(|(_, s)| jual_bersih(*s, b))
                    .sum()
            })
            .unwrap_or(0.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                summary_card(ui, "Total Pengeluaran", idr(total_beli));
                summary_card(ui, "Total Berat", format!("{} gr", fmt_num(total_berat)));
                summary_card(ui, "Aset (harga buyback)", buyback.map(|_| idr(total_aset)).unwrap_or("-".into()));
                summary_card(ui, "Laba Terealisasi", idr(realized));
                summary_card(ui, "Profit", idr(profit));
                summary_card(ui, "Return", format!("{:.1}x", ret));
                summary_card(ui, "Aset Haul (≥ 1 thn)", buyback.map(|_| idr(aset_haul)).unwrap_or("-".into()));
                summary_card(ui, "Zakat 2,5% (haul)", buyback.map(|_| idr(aset_haul * ZAKAT)).unwrap_or("-".into()));
            });
            ui.add_space(4.0);
            if buyback.is_none() {
                ui.colored_label(egui::Color32::GOLD, "belum ada harga buyback — buka tab Harga Hari Ini lalu Ambil Harga");
            } else if let Some(tgl) = tgl_harga {
                let umur = (Local::now().date_naive() - tgl).num_days().max(0);
                if umur > 1 {
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 160, 0),
                        format!(
                            "⚠ Harga buyback: {}{} ({} hari lalu) — perbarui di tab Harga Hari Ini",
                            idr(buyback.unwrap()),
                            "/gram",
                            umur
                        ),
                    );
                } else {
                    ui.colored_label(
                        egui::Color32::GRAY,
                        format!("Harga buyback: {}{} — {}", idr(buyback.unwrap()), "/gram", tgl_id(tgl)),
                    );
                }
            }
        });
        ui.add_space(6.0);

        // tombol tambah + impor
        ui.horizontal(|ui| {
            if ui.button("➕ Tambah Pembelian").clicked() {
                self.form = Some(FormState {
                    id: None,
                    tanggal: jiff::civil::Date::strptime("%Y-%m-%d", &Local::now().date_naive().format("%Y-%m-%d").to_string()).unwrap(),
                    jenis_idx: 0,
                    varian: String::new(),
                    jml: "1".into(),
                    berat: String::new(),
                    harga: String::new(),
                    adding_jenis: false,
                    new_jenis: String::new(),
                    error: String::new(),
                });
            }
            if ui.button("📥 Migrasi dari Excel lama").clicked() {
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter("Excel", &["xlsx", "xls"])
                    .pick_file()
                {
                    match excel::import_xlsx(&file.display().to_string(), self.db_mut()) {
                        Ok(msg) => self.status = msg,
                        Err(e) => self.status = format!("Migrasi gagal: {e}"),
                    }
                }
            }
            if ui.button("📤 Ekspor Excel").clicked() {
                let nama = format!("raksaemas-laporan-{}.xlsx", Local::now().date_naive().format("%Y-%m-%d"));
                if let Some(file) = rfd::FileDialog::new()
                    .set_file_name(&nama)
                    .add_filter("Excel", &["xlsx"])
                    .save_file()
                {
                    match export::write_xlsx(
                        &file.display().to_string(),
                        &purchases,
                        &sales,
                        &biaya_jual,
                        &self.db().prices(),
                    ) {
                        Ok(msg) => self.status = msg,
                        Err(e) => self.status = format!("Ekspor gagal: {e}"),
                    }
                }
            }
            ui.separator();
            if ui.button("💾 Backup DB").clicked() {
                let nama = format!("raksaemas-backup-{}.db", Local::now().date_naive().format("%Y-%m-%d"));
                if let Some(file) = rfd::FileDialog::new()
                    .set_file_name(&nama)
                    .add_filter("Database", &["db"])
                    .save_file()
                {
                    match self.db().backup_to(&file.display().to_string()) {
                        Ok(()) => self.status = format!("Backup tersimpan: {}", file.display()),
                        Err(e) => self.status = e,
                    }
                }
            }
            if ui.button("♻️ Pulihkan dari Backup").clicked() {
                if let Some(file) = rfd::FileDialog::new().pick_file() {
                    self.pending_restore = Some(file.display().to_string());
                    self.confirm_reset = false;
                }
            }
            if ui.button("🗑 Reset DB").clicked() {
                self.confirm_reset = true;
            }
        });

        if let Some(path) = self.pending_restore.clone() {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::GOLD, format!("Timpa database saat ini dengan {path}?"));
                if ui.button("Ya, pulihkan").clicked() {
                    match self.db_mut().restore_from(&path) {
                        Ok(()) => {
                            self.jenis_list = self.db().jenis_list();
                            self.status = format!("Database dipulihkan dari {path}");
                        }
                        Err(e) => self.status = format!("Pulihkan gagal: {e}"),
                    }
                    self.pending_restore = None;
                }
                if ui.button("Batal").clicked() {
                    self.pending_restore = None;
                }
            });
        }

        if self.confirm_reset {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::RED, "Reset database? Semua pembelian, penjualan & riwayat harga akan dihapus. Disarankan backup dulu.");
                if ui.button("Ya, reset").clicked() {
                    match self.db().reset() {
                        Ok(()) => self.status = "Database dikosongkan.".into(),
                        Err(e) => self.status = format!("Reset gagal: {e}"),
                    }
                    self.confirm_reset = false;
                }
                if ui.button("Batal").clicked() {
                    self.confirm_reset = false;
                }
            });
        }

        // form tambah/edit (ui_form mengembalikan true jika harus ditutup)
        let mut form = self.form.take();
        if let Some(f) = &mut form {
            if self.ui_form(ui, f) {
                form = None;
            }
        }
        self.form = form;

        if oversold {
            ui.colored_label(
                egui::Color32::RED,
                "⚠ Ada catatan penjualan melebihi total stok pembelian — periksa tab Penjualan",
            );
        }

        ui.add_space(6.0);
        let mut action: Option<(&Purchase, bool)> = None; // (purchase, hapus?)
        // scroll horizontal: tabel lebih lebar dari window
        egui::ScrollArea::horizontal()
            .id_salt("inventaris_hscroll")
            .show(ui, |ui| {
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::auto().at_least(85.0))
            .column(Column::auto().at_least(140.0))
            .column(Column::initial(160.0).at_least(60.0))
            .column(Column::initial(45.0))
            .column(Column::initial(70.0))
            .column(Column::initial(115.0))
            .column(Column::initial(120.0))
            .column(Column::initial(120.0))
            .column(Column::initial(130.0))
            .column(Column::initial(130.0))
            .column(Column::initial(60.0))
            .column(Column::initial(110.0))
            .header(22.0, |mut header| {
                for t in ["Tanggal", "Jenis", "Varian", "Jml", "Berat", "Sisa", "Harga Beli", "Beli/gr", "Jual Hari Ini", "Profit", "Haul", "Aksi"] {
                    header.col(|ui| { ui.strong(t); });
                }
            })
            .body(|mut body| {
                for (i, p) in purchases.iter().enumerate() {
                    body.row(20.0, |mut row| {
                        row.col(|ui| { ui.label(p.tanggal.format("%Y-%m-%d").to_string()); });
                        row.col(|ui| { ui.label(&p.jenis); });
                        row.col(|ui| { ui.label(&p.varian); });
                        row.col(|ui| { ui.label(p.jml.to_string()); });
                        row.col(|ui| { ui.label(berat_label(p.berat_gr)); });
                        row.col(|ui| {
                            if sisa[i] < p.berat_gr - 1e-9 {
                                // ada yang terjual: tampilkan sisa buah + berat
                                let unit = p.berat_gr / p.jml.max(1) as f64;
                                let n = (sisa[i] / unit).round() as i64;
                                let n = n.clamp(0, p.jml);
                                ui.colored_label(
                                    egui::Color32::from_rgb(120, 200, 120),
                                    format!("{n} buah · {}", berat_label(sisa[i])),
                                );
                            } else {
                                ui.label(berat_label(sisa[i]));
                            }
                        });
                        row.col(|ui| { ui.label(idr(p.harga_beli)); });
                        row.col(|ui| { ui.label(idr(p.harga_beli / p.berat_gr)); });
                        let jual = buyback.map(|b| jual_bersih(sisa[i], b));
                        row.col(|ui| {
                            match jual {
                                Some(j) => { ui.label(idr(j)); }
                                None => { ui.label("-"); }
                            }
                        });
                        row.col(|ui| {
                            if let Some(j) = jual {
                                // profit atas berat yang MASIH dipegang (biaya pokok proporsional)
                                let biaya_sisa = sisa[i] * p.harga_beli / p.berat_gr;
                                let pr = j - biaya_sisa;
                                if pr >= 0.0 {
                                    ui.colored_label(egui::Color32::LIGHT_GREEN, format!("+{}", idr(pr)));
                                } else {
                                    ui.colored_label(egui::Color32::LIGHT_RED, format!("-{}", idr(-pr)));
                                }
                            } else { ui.label("-"); }
                        });
                        row.col(|ui| {
                            let d = (Local::now().date_naive() - p.tanggal).num_days();
                            ui.label(format!("{d} hr"));
                        });
                        row.col(|ui| {
                            ui.horizontal(|ui| {
                                if ui.small_button("✏️").clicked() {
                                    action = Some((p, false));
                                }
                                if ui.small_button("🗑").clicked() {
                                    action = Some((p, true));
                                }
                            });
                        });
                    });
                }
            });
            });

        if let Some((p, hapus)) = action {
            if hapus {
                self.confirm_delete = Some(p.id);
            } else {
                self.form = Some(FormState {
                    id: Some(p.id),
                    tanggal: jiff::civil::Date::strptime("%Y-%m-%d", &p.tanggal.format("%Y-%m-%d").to_string()).unwrap_or_else(|_| jiff::civil::Date::strptime("%Y-%m-%d", &Local::now().date_naive().format("%Y-%m-%d").to_string()).unwrap()),
                    jenis_idx: self.jenis_list.iter().position(|j| *j == p.jenis).unwrap_or(0),
                    varian: p.varian.clone(),
                    jml: p.jml.to_string(),
                    berat: fmt_num(p.berat_gr / p.jml.max(1) as f64),
                    harga: format!("{:.0}", p.harga_beli),
                    adding_jenis: false,
                    new_jenis: String::new(),
                    error: String::new(),
                });
            }
        }

        if let Some(id) = self.confirm_delete {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::RED, format!("Hapus pembelian #{id}?"));
                if ui.button("Ya, hapus").clicked() {
                    let _ = self.db_mut().delete_purchase(id);
                    self.confirm_delete = None;
                    self.status = format!("Pembelian #{id} dihapus.");
                }
                if ui.button("Batal").clicked() {
                    self.confirm_delete = None;
                }
            });
        }
    }

    fn ui_penjualan(&mut self, ui: &mut egui::Ui) {
        let purchases = self.db().purchases();
        let sales = self.db().sales();
        let (sisa, biaya_jual, oversold) = alokasi_penjualan(&purchases, &sales);

        let total_gr: f64 = sales.iter().map(|s| s.berat_gr).sum();
        let total_rupiah: f64 = sales.iter().map(|s| s.harga_jual).sum();
        let realized: f64 = sales.iter().zip(&biaya_jual).map(|(s, c)| s.harga_jual - c).sum();
        let stok_sisa: f64 = sisa.iter().sum();

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                summary_card(ui, "Total Terjual", format!("{} gr", fmt_num(total_gr)));
                summary_card(ui, "Total Diterima", idr(total_rupiah));
                summary_card(ui, "Laba Terealisasi (FIFO)", idr(realized));
                summary_card(ui, "Sisa Stok", format!("{} gr", fmt_num(stok_sisa.max(0.0))));
            });
        });
        if oversold {
            ui.colored_label(
                egui::Color32::RED,
                "⚠ Ada penjualan melebihi total stok pembelian — berat yang tidak berasal dari lot mana pun tidak dihitung dalam biaya pokok",
            );
        }

        ui.add_space(6.0);
        if ui.button("➕ Tambah Penjualan").clicked() {
            self.sale_form = Some(SaleFormState {
                id: None,
                tanggal: jiff::civil::Date::strptime("%Y-%m-%d", &Local::now().date_naive().format("%Y-%m-%d").to_string()).unwrap(),
                lot: None,
                jml: "1".into(),
                harga: String::new(),
                error: String::new(),
            });
        }

        // form tambah/edit penjualan
        let mut form = self.sale_form.take();
        if let Some(f) = &mut form {
            if self.ui_sale_form(ui, f) {
                form = None;
            }
        }
        self.sale_form = form;

        ui.add_space(6.0);
        let mut action: Option<(i64, bool)> = None; // (sale id, hapus?)
        egui::ScrollArea::horizontal()
            .id_salt("penjualan_hscroll")
            .show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::auto().at_least(85.0))
                    .column(Column::auto().at_least(180.0))
                    .column(Column::initial(80.0))
                    .column(Column::initial(130.0))
                    .column(Column::initial(120.0))
                    .column(Column::initial(130.0))
                    .column(Column::initial(120.0))
                    .column(Column::initial(110.0))
                    .header(22.0, |mut header| {
                        for t in ["Tanggal", "Lot Asal", "Berat", "Harga Jual", "Jual/gr", "Biaya Pokok", "Laba/Rugi", "Aksi"] {
                            header.col(|ui| { ui.strong(t); });
                        }
                    })
                    .body(|mut body| {
                        for (i, s) in sales.iter().enumerate() {
                            body.row(20.0, |mut row| {
                                row.col(|ui| { ui.label(s.tanggal.format("%Y-%m-%d").to_string()); });
                                row.col(|ui| {
                                    match s.purchase_id.and_then(|pid| purchases.iter().position(|p| p.id == pid)) {
                                        Some(k) => {
                                            let p = &purchases[k];
                                            ui.label(format!("{} · {}", p.tanggal.format("%Y-%m-%d"), p.jenis));
                                        }
                                        None => { ui.weak("(FIFO)"); }
                                    }
                                });
                                row.col(|ui| { ui.label(berat_label(s.berat_gr)); });
                                row.col(|ui| { ui.label(idr(s.harga_jual)); });
                                row.col(|ui| { ui.label(idr(s.harga_jual / s.berat_gr)); });
                                row.col(|ui| { ui.label(idr(biaya_jual[i])); });
                                row.col(|ui| {
                                    let pr = s.harga_jual - biaya_jual[i];
                                    if pr >= 0.0 {
                                        ui.colored_label(egui::Color32::LIGHT_GREEN, format!("+{}", idr(pr)));
                                    } else {
                                        ui.colored_label(egui::Color32::LIGHT_RED, format!("-{}", idr(-pr)));
                                    }
                                });
                                row.col(|ui| {
                                    ui.horizontal(|ui| {
                                        if ui.small_button("✏️").clicked() {
                                            action = Some((s.id, false));
                                        }
                                        if ui.small_button("🗑").clicked() {
                                            action = Some((s.id, true));
                                        }
                                    });
                                });
                            });
                        }
                    });
            });

        if let Some((id, hapus)) = action {
            if hapus {
                self.confirm_delete_sale = Some(id);
            } else if let Some(s) = sales.iter().find(|s| s.id == id) {
                self.sale_form = Some(SaleFormState {
                    id: Some(s.id),
                    tanggal: jiff::civil::Date::strptime("%Y-%m-%d", &s.tanggal.format("%Y-%m-%d").to_string()).unwrap_or_else(|_| jiff::civil::Date::strptime("%Y-%m-%d", &Local::now().date_naive().format("%Y-%m-%d").to_string()).unwrap()),
                    lot: s.purchase_id.and_then(|pid| purchases.iter().position(|p| p.id == pid)),
                    jml: {
                        // turunkan jumlah buah dari berat & berat-per-buah lot
                        let unit = purchases
                            .iter()
                            .find(|p| Some(p.id) == s.purchase_id)
                            .map(|p| p.berat_gr / p.jml.max(1) as f64)
                            .unwrap_or(s.berat_gr);
                        if unit > 0.0 { (s.berat_gr / unit).round().max(1.0) as i64 } else { 1 }.to_string()
                    },
                    harga: {
                        let mut h = format!("{:.0}", s.harga_jual);
                        format_rupiah_live(&mut h);
                        h
                    },
                    error: String::new(),
                });
            }
        }

        if let Some(id) = self.confirm_delete_sale {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::RED, format!("Hapus penjualan #{id}?"));
                if ui.button("Ya, hapus").clicked() {
                    let _ = self.db_mut().delete_sale(id);
                    self.confirm_delete_sale = None;
                    self.status = format!("Penjualan #{id} dihapus.");
                }
                if ui.button("Batal").clicked() {
                    self.confirm_delete_sale = None;
                }
            });
        }
    }

    /// Mengembalikan `true` jika form penjualan harus ditutup (Simpan sukses / Batal).
    fn ui_sale_form(&mut self, ui: &mut egui::Ui, form: &mut SaleFormState) -> bool {
        let mut close = false;
        let purchases = self.db().purchases();
        // sisa per lot, di luar penjualan yang sedang diedit
        let mut sisa_lots: Vec<f64> = purchases.iter().map(|p| p.berat_gr).collect();
        for s in self.db().sales().iter().filter(|s| Some(s.id) != form.id) {
            if let Some(pid) = s.purchase_id {
                if let Some(i) = purchases.iter().position(|p| p.id == pid) {
                    sisa_lots[i] -= s.berat_gr;
                }
            }
        }
        let sisa_lots: Vec<f64> = sisa_lots.iter().map(|x| x.max(0.0)).collect();
        let opts: Vec<usize> = (0..purchases.len()).filter(|&i| sisa_lots[i] > 1e-9).collect();

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.strong(form.id.map(|i| format!("Edit Penjualan #{i}")).unwrap_or("Tambah Penjualan".into()));

            ui.add(DatePickerButton::new(&mut form.tanggal));

            // pilihan lot asal (wajib)
            if opts.is_empty() {
                ui.colored_label(egui::Color32::GOLD, "tidak ada stok tersisa — catat pembelian dulu di tab Inventaris");
            } else {
                // auto-pilih lot pertama yang masih bersisa bila belum/valid
                if !form.lot.map(|l| opts.contains(&l)).unwrap_or(false) {
                    form.lot = opts.first().copied();
                }
                let sisa_teks = form.lot.map(|l| fmt_num(sisa_lots[l])).unwrap_or_default();
                let label = form.lot
                    .and_then(|l| purchases.get(l))
                    .map(|p| {
                        let v = if p.varian.is_empty() { String::new() } else { format!(" ({})", p.varian) };
                        format!("{} · {}{} — sisa {} gr", p.tanggal.format("%Y-%m-%d"), p.jenis, v, sisa_teks)
                    })
                    .unwrap_or_else(|| "(pilih lot)".into());
                egui::ComboBox::from_id_salt("lot_asal")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for &l in &opts {
                            let p = &purchases[l];
                            let v = if p.varian.is_empty() { String::new() } else { format!(" ({})", p.varian) };
                            ui.selectable_value(
                                &mut form.lot,
                                Some(l),
                                format!("{} · {}{} · sisa {} gr", p.tanggal.format("%Y-%m-%d"), p.jenis, v, fmt_num(sisa_lots[l])),
                            );
                        }
                    });
            }

            // jumlah buah: dropdown 1..maks sesuai sisa stok lot terpilih (guardrail)
            let unit = form.lot.and_then(|l| purchases.get(l)).map(|p| p.berat_gr / p.jml.max(1) as f64);
            let sisa_lot = form.lot.map(|l| sisa_lots[l]);
            if let (Some(u), Some(sl)) = (unit, sisa_lot) {
                let maks = (sl / u).floor() as usize;
                if maks >= 1 {
                    let mut selected = form
                        .jml
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|j| (1..=maks).contains(j))
                        .unwrap_or(1);
                    egui::ComboBox::from_id_salt("jml_jual")
                        .selected_text(format!("{selected} buah → total {} gr", fmt_num(selected as f64 * u)))
                        .show_ui(ui, |ui| {
                            for i in 1..=maks {
                                ui.selectable_value(
                                    &mut selected,
                                    i,
                                    format!("{i} buah · {} gr", fmt_num(i as f64 * u)),
                                );
                            }
                        });
                    form.jml = selected.to_string();
                } else {
                    ui.colored_label(egui::Color32::GOLD, "lot ini sudah habis terjual — pilih lot lain");
                }
            }
            ui.horizontal(|ui| {
                ui.label("Uang diterima");
                ui.text_edit_singleline(&mut form.harga);
                if form.harga.trim().is_empty() {
                    ui.colored_label(egui::Color32::GRAY, "Rp");
                }
            });
            format_rupiah_live(&mut form.harga);

            if !form.error.is_empty() {
                ui.colored_label(egui::Color32::RED, &form.error);
            }
            ui.horizontal(|ui| {
                if ui.button("💾 Simpan").clicked() {
                    let tanggal = NaiveDate::parse_from_str(&form.tanggal.to_string(), "%Y-%m-%d");
                    let jml = form.jml.trim().parse::<f64>().ok();
                    let harga = form.harga.trim().replace('.', "").parse::<f64>();
                    let lot_valid = form.lot.map(|l| l < purchases.len()).unwrap_or(false);
                    // total berat = jml × berat per buah lot terpilih
                    let berat = jml.and_then(|j| {
                        form.lot.and_then(|l| purchases.get(l)).map(|p| j * (p.berat_gr / p.jml.max(1) as f64))
                    });
                    match (tanggal, berat, harga) {
                        (Ok(t), Some(b), Ok(h)) if b > 0.0 && h > 0.0 && lot_valid => {
                            let sisa = sisa_lots[form.lot.unwrap()];
                            if b > sisa + 1e-9 {
                                let maks = (sisa / form.lot.and_then(|l| purchases.get(l)).map(|p| p.berat_gr / p.jml.max(1) as f64).unwrap_or(1.0)).floor();
                                form.error = format!("melebihi sisa lot terpilih (maks {} buah · sisa {} gr)", maks as i64, fmt_num(sisa));
                            } else {
                                let pid = purchases[form.lot.unwrap()].id;
                                let s = Sale {
                                    id: form.id.unwrap_or(0),
                                    tanggal: t,
                                    berat_gr: b,
                                    harga_jual: h,
                                    purchase_id: Some(pid),
                                };
                                let res = match form.id {
                                    Some(_) => self.db_mut().update_sale(&s),
                                    None => self.db_mut().add_sale(&s),
                                };
                                match res {
                                    Ok(()) => {
                                        self.status = "Penjualan tersimpan.".into();
                                        close = true;
                                    }
                                    Err(e) => form.error = format!("gagal simpan: {e}"),
                                }
                            }
                        }
                        _ => form.error = "jumlah & uang diterima tidak valid (jumlah ≥ 1, uang > 0)".into(),
                    }
                }
                if ui.button("Batal").clicked() {
                    close = true;
                }
            });
        });
        close
    }

    /// Mengembalikan `true` jika form harus ditutup (Simpan sukses / Batal).
    fn ui_form(&mut self, ui: &mut egui::Ui, form: &mut FormState) -> bool {
        let mut close = false;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.strong(form.id.map(|i| format!("Edit Pembelian #{i}")).unwrap_or("Tambah Pembelian".into()));

            // tanggal: date picker
            ui.add(DatePickerButton::new(&mut form.tanggal));

            // jenis: dropdown + tambah jenis baru
            let jenis_opts = self.jenis_list.clone();
            let mut pilih_idx = form.jenis_idx.min(jenis_opts.len().saturating_sub(1));
            let selected = jenis_opts.get(pilih_idx).cloned().unwrap_or_else(|| "(kosong)".to_string());
            egui::ComboBox::from_id_salt("jenis")
                .selected_text(&selected)
                .show_ui(ui, |ui| {
                    for (i, j) in jenis_opts.iter().enumerate() {
                        ui.selectable_value(&mut pilih_idx, i, j);
                    }
                    ui.separator();
                    if ui.selectable_label(false, "➕ Tambah jenis baru...").clicked() {
                        form.adding_jenis = true;
                    }
                });
            form.jenis_idx = pilih_idx;
            if form.adding_jenis {
                let mut simpan = false;
                ui.horizontal(|ui| {
                    ui.label("Jenis baru:");
                    ui.text_edit_singleline(&mut form.new_jenis);
                    if ui.button("Tambah").clicked() && !form.new_jenis.trim().is_empty() {
                        simpan = true;
                    }
                });
                if simpan {
                    let nama = form.new_jenis.trim().to_string();
                    let _ = self.db_mut().add_jenis(&nama);
                    self.jenis_list = self.db().jenis_list();
                    form.jenis_idx = self.jenis_list.iter().position(|j| *j == nama).unwrap_or(0);
                    form.adding_jenis = false;
                    form.new_jenis.clear();
                }
            }

            // varian, jumlah, berat per buah, harga
            ui.horizontal(|ui| {
                ui.label("Varian");
                ui.text_edit_singleline(&mut form.varian);
                ui.label("Jumlah (buah)");
                ui.text_edit_singleline(&mut form.jml);
            });
            let jml: f64 = form.jml.trim().parse().unwrap_or(1.0);
            let per_buah: f64 = form.berat.trim().replace(',', ".").parse().unwrap_or(0.0);
            ui.horizontal(|ui| {
                ui.label("Berat per buah (gr)");
                ui.text_edit_singleline(&mut form.berat);
                if per_buah > 0.0 && jml >= 1.0 {
                    ui.colored_label(
                        egui::Color32::GRAY,
                        format!("→ total {} gr", fmt_num(jml * per_buah)),
                    );
                }
            });
            ui.horizontal(|ui| {
                ui.label("Harga beli total (Rp)");
                ui.text_edit_singleline(&mut form.harga);
            });
            if !form.error.is_empty() {
                ui.colored_label(egui::Color32::RED, &form.error);
            }
            ui.horizontal(|ui| {
                if ui.button("💾 Simpan").clicked() {
                    let jenis = self.jenis_list.get(form.jenis_idx).cloned();
                    let tanggal = NaiveDate::parse_from_str(&form.tanggal.to_string(), "%Y-%m-%d");
                    let jml_i = form.jml.trim().parse::<i64>().unwrap_or(0);
                    let berat = form.berat.trim().replace(',', ".").parse::<f64>();
                    let harga = form.harga.trim().replace('.', "").replace(',', "").parse::<f64>();
                    match (jenis, tanggal, berat, harga) {
                        (Some(jenis), Ok(t), Ok(b), Ok(h)) if b > 0.0 && h > 0.0 && jml_i >= 1 => {
                            let p = Purchase {
                                id: form.id.unwrap_or(0),
                                tanggal: t,
                                jenis,
                                varian: form.varian.trim().to_string(),
                                jml: jml_i,
                                berat_gr: jml_i as f64 * b,
                                harga_beli: h,
                            };
                            let res = match form.id {
                                Some(_) => self.db_mut().update_purchase(&p),
                                None => self.db_mut().add_purchase(&p),
                            };
                            match res {
                                Ok(()) => {
                                    self.status = "Pembelian tersimpan.".into();
                                    close = true;
                                }
                                Err(e) => form.error = format!("gagal simpan: {e}"),
                            }
                        }
                        _ => form.error = "jumlah/berat/harga tidak valid (jumlah ≥ 1, berat & harga > 0)".into(),
                    }
                }
                if ui.button("Batal").clicked() {
                    close = true;
                }
            });
        });
        close
    }

    fn ui_harga_hari_ini(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let btn = match self.fetch_state {
                FetchState::Fetching => "⏳ Mengambil...",
                _ => "🔄 Ambil Harga dari Web (harga-emas.org)",
            };
            let enabled = !matches!(self.fetch_state, FetchState::Fetching);
            if ui.add_enabled(enabled, egui::Button::new(btn)).clicked() {
                self.start_fetch();
            }
            if let Some(p) = &self.prices {
                ui.separator();
                ui.label(format!("Update Antam: {}", p.antam_updated));
                ui.separator();
                let harga_1gr = p.table.iter().find(|(w, ..)| *w == 1.0).map(|t| (t.1, p.buyback_per_gram));
                if ui.button("💾 Simpan ke Riwayat").clicked() {
                    if let Some((beli, buy)) = harga_1gr {
                        self.db_mut().save_price(Local::now().date_naive(), beli, buy);
                        self.status = "Harga hari ini tersimpan ke riwayat.".into();
                    }
                }
            }
        });

        match &self.prices {
            None => {
                ui.add_space(20.0);
                ui.label("Belum ada data harga. Tekan tombol di atas untuk mengambil harga hari ini.");
            }
            Some(p) => {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.strong(format!("Harga buyback: {}/gram", idr(p.buyback_per_gram)));
                });
                ui.add_space(6.0);
                TableBuilder::new(ui)
                    .striped(true)
                    .column(Column::initial(90.0))
                    .column(Column::initial(140.0))
                    .column(Column::initial(140.0))
                    .column(Column::initial(140.0))
                    .header(22.0, |mut header| {
                        for t in ["Berat", "Harga Antam", "+ Pajak 0,25%", "Pegadaian"] {
                            header.col(|ui| { ui.strong(t); });
                        }
                    })
                    .body(|mut body| {
                        for (w, antam, pegad) in p.table.iter() {
                            body.row(20.0, |mut row| {
                                row.col(|ui| { ui.label(berat_label(*w)); });
                                row.col(|ui| { ui.monospace(idr(*antam)); });
                                row.col(|ui| { ui.monospace(idr(antam * (1.0 + PAJAK))); });
                                row.col(|ui| { ui.monospace(idr(*pegad)); });
                            });
                        }
                    });
            }
        }
    }

    fn ui_riwayat(&mut self, ui: &mut egui::Ui) {
        let points: Vec<PricePoint> = self.db().prices();
        let n_points = points.len();
        if points.is_empty() {
            ui.add_space(20.0);
            ui.label("Riwayat harga masih kosong. Simpan harga dari tab Harga Hari Ini, atau impor dari Excel.");
            return;
        }

        // sumbu X = hari sejak epoch (agar tanggal nyata, bukan indeks)
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
        let to_days = |d: NaiveDate| d.signed_duration_since(epoch).num_days() as f64;
        let hari_ini = to_days(Local::now().date_naive());
        let data_tertua = points.iter().map(|p| to_days(p.date)).fold(f64::INFINITY, f64::min);

        let xs_beli: Vec<[f64; 2]> = points.iter().map(|p| [to_days(p.date), p.beli_pergram]).collect();
        let xs_buy: Vec<[f64; 2]> = points.iter().map(|p| [to_days(p.date), p.buyback_pergram]).collect();

        // batas scroll: kanan = hari ini, kiri = data tertua (min 1 hari lebar)
        let batas_kanan = hari_ini;
        let batas_kiri = data_tertua.min(hari_ini - 1.0);

        // sumbu Y dikunci: semua data vertikal selalu ter-render, tidak bisa digeser
        let y_all: Vec<f64> = xs_beli.iter().chain(xs_buy.iter()).map(|p| p[1]).collect();
        let ymin = y_all.iter().cloned().fold(f64::INFINITY, f64::min);
        let ymax = y_all.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let pad = (ymax - ymin) * 0.05 + 1.0;
        let y_lo = ymin - pad;
        let y_hi = ymax + pad;

        egui_plot::Plot::new("riwayat")
            .height(280.0)
            .allow_zoom(false) // scroll tidak lagi untuk zoom
            .allow_drag(true)
            // tampilan awal: 12 bulan terakhir sampai hari ini
            .default_x_bounds(hari_ini - 365.0, hari_ini)
            .default_y_bounds(y_lo, y_hi)
            // tooltip saat hover: nama seri, tanggal, dan harga (wajib diisi,
            // kalau tidak egui_plot tidak menampilkan apa-apa)
            .label_formatter(move |pos| match pos {
                egui_plot::HoverPosition::NearDataPoint { plot_name, position, .. } => {
                    let days = position.x.round() as i64;
                    let tanggal = epoch
                        .checked_add_days(chrono::Days::new(days.max(0) as u64))
                        .map(|d| d.format("%d %b %Y").to_string())
                        .unwrap_or_default();
                    Some(format!("{plot_name}\n{tanggal}\n{}", idr(position.y)))
                }
                egui_plot::HoverPosition::Elsewhere { .. } => None,
            })
            .x_axis_formatter(move |mark: egui_plot::GridMark, _| {
                let days = mark.value.round() as i64;
                epoch
                    .checked_add_days(chrono::Days::new(days.max(0) as u64))
                    .map(|d| d.format("%d %b %y").to_string())
                    .unwrap_or_default()
            })
            .show(ui, |ui_plot| {
                // kunci sumbu X: tidak bisa scroll ke kanan melewati hari ini,
                // dan tidak ke kiri melewati data tertua. Sumbu Y tidak disentuh.
                let (bmin, bmax) = {
                    let b = ui_plot.plot_bounds();
                    (b.min(), b.max())
                };
                // jangan ubah lebar jendela (kalau tidak, mentok = "zoom in" permanen):
                // lebar tetap, posisinya saja digeser sepanjang batas yang diizinkan
                let lebar = (bmax[0] - bmin[0]).max(1.0);
                let lebar = lebar.min((batas_kanan - batas_kiri).max(1.0));
                let min_x = bmin[0].clamp(batas_kiri, (batas_kanan - lebar).max(batas_kiri));
                let max_x = min_x + lebar;
                if min_x != bmin[0] || max_x != bmax[0] {
                    ui_plot.set_plot_bounds_x(min_x..=max_x);
                }
                // kunci sumbu Y: kembalikan ke rentang semua data bila tergeser
                if bmin[1] < y_lo || bmax[1] > y_hi {
                    ui_plot.set_plot_bounds_y(y_lo..=y_hi);
                }
                ui_plot.add(
                    egui_plot::Line::new("Harga beli/gr", xs_beli)
                        .stroke(egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 200, 50))),
                );
                ui_plot.add(
                    egui_plot::Line::new("Harga buyback/gr", xs_buy)
                        .stroke(egui::Stroke::new(2.0, egui::Color32::from_rgb(80, 200, 120))),
                );
            });
        ui.label(egui::RichText::new(format!("{} titik data · scroll kiri untuk melihat data lama", n_points)).small().weak());
        ui.add_space(6.0);

        TableBuilder::new(ui)
            .striped(true)
            .column(Column::initial(110.0))
            .column(Column::initial(140.0))
            .column(Column::initial(140.0))
            .header(22.0, |mut header| {
                for t in ["Tanggal", "Harga Beli/gr", "Harga Buyback/gr"] {
                    header.col(|ui| { ui.strong(t); });
                }
            })
            .body(|body| {
                body.rows(20.0, points.len(), |mut row| {
                    let p = &points[row.index()];
                    row.col(|ui| { ui.label(p.date.format("%Y-%m-%d").to_string()); });
                    row.col(|ui| { ui.monospace(idr(p.beli_pergram)); });
                    row.col(|ui| { ui.monospace(idr(p.buyback_pergram)); });
                });
            });
    }
}

fn summary_card(ui: &mut egui::Ui, title: &str, value: String) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.weak(title);
            ui.strong(egui::RichText::new(value).size(16.0));
        });
    });
}

/// Decode icon PNG (disematkan saat build) jadi IconData untuk window/taskbar.
fn load_icon() -> egui::IconData {
    let mut reader = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icon.png")))
        .read_info()
        .expect("icon.png tidak valid");
    let fallback = (reader.info().width * reader.info().height * 4) as usize;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(fallback)];
    let info = reader.next_frame(&mut buf).expect("gagal decode icon.png");
    egui::IconData {
        rgba: buf,
        width: info.width,
        height: info.height,
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_title("RaksaEmas")
            .with_app_id("raksaemas") // penting di Wayland: dock GNOME memakai app_id + .desktop
            .with_icon(std::sync::Arc::new(load_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "RaksaEmas",
        options,
        Box::new(move |_cc| Ok(Box::new(App::baru()))),
    )
}#[cfg(test)]
pub static TEST_HOME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alokasi_penjualan_dan_tautan_lot() {
        use chrono::NaiveDate;
        let lot = |id: i64, t: NaiveDate, berat: f64, harga: f64| Purchase {
            id,
            tanggal: t,
            jenis: String::new(),
            varian: String::new(),
            jml: 1,
            berat_gr: berat,
            harga_beli: harga,
        };
        let t1 = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let purchases = vec![
            lot(1, t1, 25.0, 25_000_000.0),              // @1jt/gr
            lot(2, NaiveDate::from_ymd_opt(2025, 6, 1).unwrap(), 25.0, 30_000_000.0), // @1,2jt/gr
        ];

        // penjualan tertaut lot 2: 10gr -> biaya pokok 10 x 1,2jt = 12jt
        let sales = vec![Sale {
            id: 1,
            tanggal: t1,
            berat_gr: 10.0,
            harga_jual: 20_000_000.0,
            purchase_id: Some(2),
        }];
        let (sisa, biaya, oversold) = alokasi_penjualan(&purchases, &sales);
        assert!(!oversold);
        assert_eq!(sisa[0], 25.0);
        assert!((sisa[1] - 15.0).abs() < 1e-9);
        assert!((biaya[0] - 12_000_000.0).abs() < 1e-6);

        // penjualan tanpa tautan (lama) -> FIFO atas sisa: 25gr@1jt + 5gr@1,2jt = 31jt
        let sales2 = vec![
            Sale { id: 1, tanggal: t1, berat_gr: 10.0, harga_jual: 20_000_000.0, purchase_id: Some(2) },
            Sale { id: 2, tanggal: t1, berat_gr: 30.0, harga_jual: 40_000_000.0, purchase_id: None },
        ];
        let (sisa2, biaya2, oversold2) = alokasi_penjualan(&purchases, &sales2);
        assert!(!oversold2);
        assert!((biaya2[1] - 31_000_000.0).abs() < 1e-6);
        assert_eq!(sisa2[0], 0.0);
        assert!((sisa2[1] - 10.0).abs() < 1e-9);

        // oversold: jual 100gr dari stok 50gr -> biaya tetap semua stok, flag aktif
        let sales3 = vec![Sale {
            id: 1,
            tanggal: t1,
            berat_gr: 100.0,
            harga_jual: 1.0,
            purchase_id: None,
        }];
        let (_, biaya3, oversold3) = alokasi_penjualan(&purchases, &sales3);
        assert!(oversold3);
        assert!((biaya3[0] - 55_000_000.0).abs() < 1e-6);
    }

    #[test]
    fn format_rupiah_live_menambahkan_pemisah() {
        let mut s = "23000000".to_string();
        format_rupiah_live(&mut s);
        assert_eq!(s, "23.000.000");
        let mut s2 = "5".to_string();
        format_rupiah_live(&mut s2);
        assert_eq!(s2, "5");
        let mut s3 = String::new();
        format_rupiah_live(&mut s3);
        assert_eq!(s3, "");
        // input campur (misal paste "Rp 1.500.000") tetap benar
        let mut s4 = "Rp 1.500.000".to_string();
        format_rupiah_live(&mut s4);
        assert_eq!(s4, "1.500.000");
    }

    #[test]
    fn idr_memisahkan_ribuan() {
        assert_eq!(super::idr(23_712_000.0), "Rp 23.712.000");
        assert_eq!(super::idr(935_316.0), "Rp 935.316");
        assert_eq!(super::idr(0.0), "Rp 0");
        assert_eq!(super::idr(-1_500_000.0), "-Rp 1.500.000");
        assert_eq!(super::idr(2_480_600_000.0), "Rp 2.480.600.000");
    }

    #[test]
    fn jual_bersih_sesuai_excel() {
        // 25 gr @ 2.438.000 = 60.950.000 -> pajak 1,5% 914.250 + admin 10.000 = 60.025.750
        assert!((super::jual_bersih(25.0, 2_438_000.0) - 60_025_750.0).abs() < 1.0);
        // 10 gr @ 2.438.000 = 24.380.000 -> 24.380.000 - 365.700 - 10.000 = 24.004.300
        assert!((super::jual_bersih(10.0, 2_438_000.0) - 24_004_300.0).abs() < 1.0);
        // di bawah 10 jt: tanpa pajak, hanya admin
        assert!((super::jual_bersih(3.0, 2_438_000.0) - (7_314_000.0 - 10_000.0)).abs() < 1.0);
    }
}