//! Scrap harga emas Antam dari https://harga-emas.org
//! (situs resmi logammulia.com memblokir request non-browser, harga-emas.org
//! menampilkan tabel harga Antam per gram + harga buyback, di-render server-side)

pub struct ScrapedPrices {
    pub antam_updated: String, // teks "Update harga LM Antam: ..."
    pub buyback_per_gram: f64,
    /// (berat gram, harga Antam per unit, harga Pegadaian per unit)
    pub table: Vec<(f64, f64, f64)>,
}

/// Hapus tag HTML -> teks polos (cukup untuk halaman ini).
fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' '); // pemisah antar elemen agar angka tidak menyatu
            }
            _ => {
                if !in_tag {
                    out.push(c);
                }
            }
        }
    }
    out.replace("<!-- -->", " ").replace("&nbsp;", " ")
}

/// "2.480.600.000" -> 2480600000.0 ; "0.5" -> 0.5
fn parse_id_number(tok: &str) -> Option<f64> {
    let tok = tok.trim();
    if tok.is_empty() {
        return None;
    }
    // harga format Indonesia: titik pemisah ribuan, koma desimal
    if tok.contains(',') {
        tok.parse::<f64>().ok()
    } else if tok.matches('.').count() >= 2 {
        tok.replace('.', "").parse::<f64>().ok()
    } else {
        tok.parse::<f64>().ok()
    }
}

fn find_after<'a>(text: &'a str, needle: &str) -> Option<&'a str> {
    text.find(needle).map(|i| &text[i + needle.len()..])
}

pub fn parse_page(html: &str) -> Result<ScrapedPrices, String> {
    let text = strip_tags(html);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");

    // harga buyback: "Harga pembelian kembali: Rp2.421.000 /grm"
    let after = find_after(&text, "Harga pembelian kembali:").ok_or("harga buyback tidak ditemukan")?;
    let buyback_tok = after
        .split_whitespace()
        .find(|t| t.starts_with("Rp"))
        .ok_or("harga buyback tidak ditemukan")?;
    let buyback_per_gram = parse_id_number(&buyback_tok[2..]).ok_or("gagal parse harga buyback")?;

    // waktu update Antam
    let antam_updated = find_after(&text, "Update harga LM Antam:")
        .unwrap_or("tidak diketahui")
        .split("Update harga LM Pegadaian")
        .next()
        .unwrap_or("?")
        .trim()
        .to_string();

    // tabel harga per satuan: setelah "per Gram (Rp)" datang tripel
    // (berat, harga antam, harga pegadaian) berulang kali.
    let after = find_after(&text, "per Gram (Rp)")
        .and_then(|t| find_after(t, "per Gram (Rp)"))
        .ok_or("tabel harga tidak ditemukan")?;

    let mut nums: Vec<f64> = Vec::new();
    for tok in after.split_whitespace() {
        match parse_id_number(tok) {
            Some(n) if nums.len() < 60 => nums.push(n),
            _ => break,
        }
    }
    // tripel: berat, antam, pegadaian
    let mut table = Vec::new();
    let mut chunk = nums.chunks_exact(3);
    while let Some([w, a, p]) = chunk.next() {
        if *w <= 0.0 || *a <= 0.0 {
            break;
        }
        table.push((*w, *a, *p));
    }
    if table.len() < 5 {
        return Err("tabel harga tidak valid (baris terlalu sedikit)".into());
    }

    Ok(ScrapedPrices {
        antam_updated,
        buyback_per_gram,
        table,
    })
}

pub fn fetch() -> Result<ScrapedPrices, String> {
    // timeout singkat: 5 detik connect, 15 detik total (supaya cepat gagal saat offline)
    let agent = ureq::Agent::from(
        ureq::Agent::config_builder()
            .timeout_connect(Some(std::time::Duration::from_secs(5)))
            .timeout_global(Some(std::time::Duration::from_secs(15)))
            .build(),
    );
    let body: String = agent
        .get("https://harga-emas.org/")
        .header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64)")
        .call()
        .map_err(|e| match e {
            ureq::Error::Timeout(_)
            | ureq::Error::HostNotFound
            | ureq::Error::Io(_) => format!("tidak terhubung ke harga-emas.org (cek internet): {e}"),
            other => format!("gagal menghubungi harga-emas.org: {other}"),
        })?
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("gagal membaca response: {e}"))?;
    parse_page(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
    <span>Update harga LM Antam: <!-- -->23 Oktober 2026 pukul 10.46</span>
    <span>Harga pembelian kembali: <!-- -->Rp2.421.000<!-- --> <!-- -->/grm</span>
    <span>Update harga LM Pegadaian: <!-- -->29 Desember 2026</span>
    <table><tr><td>Satuan</td><td>Antam</td><td>Pegadaian</td></tr>
    <tr><td>Gram</td><td>per Gram (Rp)</td><td>per Gram (Rp)</td></tr>
    <tr><td>1000</td><td>2.480.600.000</td><td>2.246.183.000</td></tr>
    <tr><td>500</td><td>1.240.320.000</td><td>1.123.092.000</td></tr>
    <tr><td>250</td><td>620.265.000</td><td>561.546.000</td></tr>
    <tr><td>100</td><td>248.212.000</td><td>225.172.000</td></tr>
    <tr><td>50</td><td>124.145.000</td><td>112.642.000</td></tr>
    <tr><td>25</td><td>62.112.000</td><td>56.366.000</td></tr>
    <tr><td>10</td><td>25.900.000</td><td>22.668.000</td></tr>
    <tr><td>5</td><td>12.475.000</td><td>11.364.000</td></tr>
    <tr><td>2</td><td>5.020.000</td><td>4.579.000</td></tr>
    <tr><td>1</td><td>2.690.000</td><td>2.318.000</td></tr>
    <tr><td>0.5</td><td>1.390.000</td><td>1.216.000</td></tr></table>
    "#;

    #[test]
    fn parses_sample() {
        let p = parse_page(SAMPLE).unwrap();
        assert!((p.buyback_per_gram - 2_421_000.0).abs() < 1.0);
        assert_eq!(p.table.len(), 11);
        let one = p.table.iter().find(|(w, ..)| *w == 1.0).unwrap();
        assert!((one.1 - 2_690_000.0).abs() < 1.0);
        let half = p.table.iter().find(|(w, ..)| *w == 0.5).unwrap();
        assert!((half.1 - 1_390_000.0).abs() < 1.0);
    }

    #[test]
    #[ignore] // jalan manual: cargo test -- --ignored
    fn parses_live_site() {
        let html = ureq::get("https://harga-emas.org/")
            .header("User-Agent", "Mozilla/5.0")
            .call()
            .unwrap()
            .body_mut()
            .read_to_string()
            .unwrap();
        let p = parse_page(&html).unwrap();
        println!("buyback={} updated={}", p.buyback_per_gram, p.antam_updated);
        for (w, a, _) in &p.table {
            println!("{w} gr -> {a}");
        }
    }
}