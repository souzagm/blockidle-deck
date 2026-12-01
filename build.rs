fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/enderman.ico");
        res.set("ProductName", "BlockIdle Deck (Rust)");
        res.set("FileDescription", "BlockIdle Deck — Rust Edition");
        res.set("CompanyName", "BlockIdle Deck");
        let _ = res.compile();
    }
}
