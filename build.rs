fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "RaksaEmas");
        res.set("FileDescription", "Catatan investasi emas Antam");
        if let Err(e) = res.compile() {
            eprintln!("gagal embed icon windows: {e}");
        }
    }
}
