//! Gambar kecil yang disimpan di disk, supaya foto asli (sering di harddisk luar yang lambat) tidak dibaca berulang kali.
//! Nama file dibuat dari jalur foto saja, bukan waktu ubahnya: menulis tag mengubah waktu file tapi tidak gambarnya.
//! Foto yang isinya berubah dipindai ulang, dan saat itu gambarnya ditimpa.
// ponytail: gambar milik foto yang sudah dihapus tidak dibersihkan (~10 KB per foto); hapus folder `gambar` untuk mulai lagi.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::data::Cache;
use crate::wajah::{Gambar, baca, baca_minimal, ubah_ukuran};

const SISI: usize = 260;

type Kotak = [f32; 4];

fn file(foto: &Path, wajah: Option<&Kotak>) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    foto.to_string_lossy().hash(&mut h);
    if let Some(b) = wajah {
        b.map(|v| v.round() as i32).hash(&mut h);
    }
    let nama = format!("{:016x}", h.finish());
    crate::data::folder_data().join("gambar").join(&nama[..2]).join(nama + ".jpg")
}

fn buat(g: &Gambar, wajah: Option<&Kotak>) -> Gambar {
    if let Some(b) = wajah {
        return crate::pindai::potong(g, b, SISI);
    }
    let s = g.w.min(g.h);
    let (x0, y0) = ((g.w - s) / 2, (g.h - s) / 2);
    let mut px = Vec::with_capacity(s * s * 3);
    for y in y0..y0 + s {
        px.extend_from_slice(&g.px[(y * g.w + x0) * 3..(y * g.w + x0 + s) * 3]);
    }
    ubah_ukuran(&Gambar { w: s, h: s, px }, SISI, SISI)
}

/// Gagal menyimpan (disk penuh, folder tidak bisa ditulis) dibiarkan: gambarnya dibuat lagi lain kali.
fn simpan(file: &Path, g: &Gambar) {
    let mut isi = vec![];
    let jadi = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut isi, 82).encode(&g.px, g.w as u32, g.h as u32, image::ExtendedColorType::Rgb8);
    if jadi.is_ok() && file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) {
        // nama sementara per thread: dua thread bisa membuat gambar yang sama bersamaan
        let tmp = file.with_extension(format!("{:?}.tmp", std::thread::current().id()).replace(['(', ')'], ""));
        if std::fs::write(&tmp, isi).and_then(|_| std::fs::rename(&tmp, file)).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// Gambar kecil foto (`wajah` None) atau wajah, dari simpanan; kalau belum ada, dibuat dari foto aslinya.
pub fn ambil(foto: &Path, wajah: Option<&Kotak>) -> Option<Gambar> {
    let f = file(foto, wajah);
    if let Some(g) = std::fs::read(&f).ok().and_then(|b| image::load_from_memory_with_format(&b, image::ImageFormat::Jpeg).ok()) {
        let g = g.into_rgb8();
        return Some(Gambar { w: g.width() as usize, h: g.height() as usize, px: g.into_raw() });
    }
    let asli = if wajah.is_some() { baca(foto) } else { baca_minimal(foto, SISI as u16) }?;
    let g = buat(&asli, wajah);
    simpan(&f, &g);
    Some(g)
}

/// Simpan gambar kecil foto dan wajah-wajahnya dari foto yang sudah terbaca. `timpa` = fotonya baru atau berubah.
pub fn simpan_semua(foto: &Path, asli: &Gambar, wajah: &[Kotak], timpa: bool) {
    for w in std::iter::once(None).chain(wajah.iter().map(Some)) {
        let f = file(foto, w);
        if timpa || !f.exists() {
            simpan(&f, &buat(asli, w));
        }
    }
}

/// Lengkapi gambar yang belum ada untuk foto-foto `daftar`. Berhenti kalau `henti` diisi.
pub fn lengkapi(daftar: &[(PathBuf, Vec<Kotak>)], thread: usize, henti: &AtomicBool) {
    use rayon::prelude::*;
    let Ok(kolam) = rayon::ThreadPoolBuilder::new().num_threads(thread).build() else { return };
    kolam.install(|| {
        daftar.par_iter().for_each(|(foto, wajah)| {
            if henti.load(Ordering::Relaxed) || std::iter::once(None).chain(wajah.iter().map(Some)).all(|w| file(foto, w).exists()) {
                return;
            }
            if let Some(g) = baca(foto) {
                simpan_semua(foto, &g, wajah, false);
            }
        })
    });
}

/// Foto di `foto` beserta wajah yang bisa muncul di kartu.
pub fn daftar(foto: &[crate::pindai::Foto], cache: &Cache) -> Vec<(PathBuf, Vec<Kotak>)> {
    foto.iter()
        .map(|f| {
            let w = cache.get(&f.path.to_string_lossy().to_string()).map(|r| r.wajah.iter().filter(|w| crate::pindai::jelas(w)).map(|w| w.bbox).collect());
            (f.path.clone(), w.unwrap_or_default())
        })
        .collect()
}
