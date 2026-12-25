#![windows_subsystem = "windows"]

mod data;
mod gambar;
mod logika;
mod model;
mod patung;
mod pindai;
mod tag;
mod tampilan;
mod wajah;

use std::path::PathBuf;

/// `TagWajah.exe --uji <folder> <hasil.txt>`: pindai tanpa jendela, untuk mengecek hasil build.
/// Memakai folder data sementara, jadi data pengguna tidak tersentuh.
fn uji_mandiri(folder: &str, hasil: &str) {
    let tmp = std::env::temp_dir().join(format!("tw-uji-{}", std::process::id()));
    // SAFETY: masih satu thread, sebelum apa pun membaca variabel lingkungan
    unsafe { std::env::set_var("TW_DATA", &tmp) };
    let teks = (|| -> Result<String, String> {
        if !model::ada() {
            model::unduh(&|_, _| {})?;
        }
        let h = pindai::pindai(&PathBuf::from(folder), &|| wajah::Mesin::muat(&model::folder_model()), &Default::default(), &|_| {}, &mut Default::default())?;
        let wajah: usize = h.foto.iter().map(|f| f.wajah.iter().filter(|w| w.kel.is_some()).count()).sum();
        let tampil: usize = h.foto.iter().map(|f| f.wajah.iter().filter(|w| !w.sembunyi).count()).sum();
        Ok(format!("OK foto={} wajah={} tampil={} kelompok={}", h.foto.len(), wajah, tampil, h.kelompok.len()))
    })()
    .unwrap_or_else(|e| format!("GAGAL {e}"));
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::write(hasil, teks);
}

fn ikon() -> Option<eframe::egui::IconData> {
    let g = image::load_from_memory_with_format(include_bytes!("../ikon.ico"), image::ImageFormat::Ico).ok()?.to_rgba8();
    Some(eframe::egui::IconData { width: g.width(), height: g.height(), rgba: g.into_raw() })
}

fn main() -> eframe::Result {
    let a: Vec<String> = std::env::args().collect();
    if a.len() == 4 && a[1] == "--uji" {
        uji_mandiri(&a[2], &a[3]);
        return Ok(());
    }
    // `TagWajah.exe --gambar`: lengkapi gambar kecil untuk folder terakhir tanpa membuka jendela
    if a.len() == 2 && a[1] == "--gambar" {
        if let Some(f) = data::Simpanan::muat().folder {
            let foto: Vec<_> = pindai::daftar_foto(&f).into_iter().map(|path| pindai::Foto { path, wajah: vec![] }).collect();
            gambar::lengkapi(&gambar::daftar(&foto, &data::muat_cache()), 8, &Default::default());
        }
        return Ok(());
    }
    // mode demo tidak boleh menyentuh data pengguna
    if std::env::var_os("TW_DEMO").is_some() && std::env::var_os("TW_DATA").is_none() {
        // SAFETY: masih satu thread
        unsafe { std::env::set_var("TW_DATA", std::env::temp_dir().join("tw-demo")) };
    }
    let mut vp = eframe::egui::ViewportBuilder::default()
        .with_title(format!("Tag Wajah {}", env!("CARGO_PKG_VERSION")))
        .with_inner_size([1340.0, 820.0])
        .with_min_inner_size([1120.0, 700.0]);
    if let Some(i) = ikon() {
        vp = vp.with_icon(i);
    }
    eframe::run_native(
        "TagWajah",
        eframe::NativeOptions { viewport: vp, ..Default::default() },
        Box::new(|cc| Ok(Box::new(tampilan::App::new(cc)))),
    )
}
