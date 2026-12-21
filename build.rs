// Ikon dan keterangan file .exe (terlihat di Explorer).
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("ikon.ico").set("FileDescription", "Tag Wajah").set("ProductName", "Tag Wajah");
        r.compile().expect("ikon .exe gagal dipasang");
    }
    println!("cargo:rerun-if-changed=ikon.ico");
}
