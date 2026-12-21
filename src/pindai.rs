//! Memindai folder: cari semua foto JPG, baca wajahnya (yang belum ada di cache), lalu kelompokkan wajah yang mirip.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::data::{Cache, Rekaman, WajahSimpan, simpan_cache};
use crate::wajah::{Gambar, Mesin, baca};

/// Semua jenis foto yang dipindai.
pub const EXT: [&str; 11] = ["jpg", "jpeg", "png", "heic", "heif", "tif", "tiff", "webp", "bmp", "gif", "jfif"];
/// Yang kolom Tags-nya bisa ditulis Windows (sudah dicoba). WebP ditolak, BMP/GIF tidak punya kolomnya.
const EXT_TAG: [&str; 8] = ["jpg", "jpeg", "png", "heic", "heif", "tif", "tiff", "jfif"];

pub fn bisa_ditag(p: &Path) -> bool {
    p.extension().is_some_and(|x| EXT_TAG.iter().any(|e| x.eq_ignore_ascii_case(e)))
}
pub const MIN_SKOR: f32 = 0.70; // skor deteksi wajah minimum
pub const MIN_LEBAR: f32 = 40.0; // lebar wajah minimum (foto dibaca setengah ukuran, jadi 80 piksel asli)
pub const AMBANG: f32 = 0.45; // kemiripan minimum untuk orang yang sama
pub const AMBANG_KENAL: f32 = 0.50; // kemiripan minimum untuk mengisi nama otomatis

pub enum Pesan {
    Unduh(u64, u64),
    Progres(usize, usize),
    Selesai(Box<Hasil>, Cache),
    Gagal(String),
}

pub struct WajahFoto {
    pub bbox: [f32; 4],
    /// kelompok wajah; None = wajah terlalu kecil/kabur, tidak dipakai
    pub kel: Option<usize>,
}

pub struct Foto {
    pub path: PathBuf,
    pub wajah: Vec<WajahFoto>,
}

pub struct Kelompok {
    pub cent: Vec<f32>,
    /// (indeks foto, indeks wajah)
    pub anggota: Vec<(usize, usize)>,
    pub nama: Option<String>,
}

#[derive(Default)]
pub struct Hasil {
    pub foto: Vec<Foto>,
    pub kelompok: Vec<Kelompok>,
}

/// Semua foto di folder sampai folder terdalam, urut jalur.
pub fn daftar_foto(folder: &Path) -> Vec<PathBuf> {
    let mut hasil = vec![];
    let mut antre = vec![folder.to_path_buf()];
    while let Some(d) = antre.pop() {
        let Ok(isi) = std::fs::read_dir(&d) else { continue };
        for e in isi.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => antre.push(p),
                Ok(_) if p.extension().is_some_and(|x| EXT.iter().any(|e| x.eq_ignore_ascii_case(e))) => hasil.push(p),
                _ => {}
            }
        }
    }
    hasil.sort();
    hasil
}

pub fn pindai(folder: &Path, mesin: &mut Mesin, kirim: &(dyn Fn(Pesan) + Sync), cache: &mut Cache) -> Result<Hasil, String> {
    let daftar = daftar_foto(folder);
    let kunci = |p: &Path| p.to_string_lossy().to_string();
    let perlu: Vec<(PathBuf, (u64, i64))> = daftar
        .iter()
        .filter_map(|p| Some((p.clone(), crate::data::sig(p)?)))
        .filter(|(p, s)| cache.get(&kunci(p)).is_none_or(|c| c.sig != *s))
        .collect();

    // foto berikutnya dibaca (di semua inti prosesor) sambil foto sekarang diproses mesin wajah
    const POTONG: usize = 16;
    let bagian: Vec<_> = perlu.chunks(POTONG).collect();
    let baca_bagian = |b: &[(PathBuf, (u64, i64))]| -> Vec<Option<Gambar>> {
        use rayon::prelude::*;
        b.par_iter().map(|(p, _)| baca(p)).collect()
    };
    let mut gambar = bagian.first().map(|b| baca_bagian(b)).unwrap_or_default();
    let mut n = 0;
    kirim(Pesan::Progres(0, perlu.len()));
    for (k, b) in bagian.iter().enumerate() {
        let (berikut, hasil) = rayon::join(
            || bagian.get(k + 1).map(|b| baca_bagian(b)),
            || -> Result<Vec<Rekaman>, String> {
                let mut out = vec![];
                for ((_, sig), g) in b.iter().zip(&gambar) {
                    n += 1;
                    kirim(Pesan::Progres(n, perlu.len()));
                    out.push(match g {
                        None => Rekaman { sig: *sig, gagal: true, wajah: vec![] },
                        Some(g) => Rekaman {
                            sig: *sig,
                            gagal: false,
                            wajah: mesin
                                .wajah(g)?
                                .into_iter()
                                .map(|w| WajahSimpan { bbox: w.bbox, skor: w.skor, emb: w.emb.iter().map(|&v| half::f16::from_f32(v)).collect() })
                                .collect(),
                        },
                    });
                }
                Ok(out)
            },
        );
        for ((p, _), r) in b.iter().zip(hasil?) {
            cache.insert(kunci(p), r);
        }
        gambar = berikut.unwrap_or_default();
        if k % 50 == 49 {
            let _ = simpan_cache(cache);
        }
    }
    simpan_cache(cache).map_err(|e| format!("Cache tidak bisa disimpan: {e}"))?;
    Ok(kelompokkan(&daftar, cache))
}

fn mirip(cent: &[f32], emb: &[f32]) -> f32 {
    let norma = cent.iter().map(|v| v * v).sum::<f32>().sqrt() + 1e-9;
    cent.iter().zip(emb).map(|(a, b)| a * b).sum::<f32>() / norma
}

/// Wajah dari seluruh foto dikelompokkan: wajah masuk ke kelompok yang rata-ratanya paling mirip.
/// Kelompok diurutkan dari yang wajahnya paling banyak.
pub fn kelompokkan(daftar: &[PathBuf], cache: &Cache) -> Hasil {
    let mut kelompok: Vec<(Vec<f32>, Vec<(usize, usize)>)> = vec![];
    let mut foto = vec![];
    for p in daftar {
        let fi = foto.len();
        let mut wajah = vec![];
        if let Some(c) = cache.get(&p.to_string_lossy().to_string()) {
            for (wi, w) in c.wajah.iter().enumerate() {
                if w.skor < MIN_SKOR || w.bbox[2] - w.bbox[0] < MIN_LEBAR {
                    wajah.push(WajahFoto { bbox: w.bbox, kel: None });
                    continue;
                }
                let emb: Vec<f32> = w.emb.iter().map(|v| v.to_f32()).collect();
                let terbaik = kelompok
                    .iter()
                    .enumerate()
                    .map(|(i, (c, _))| (i, mirip(c, &emb)))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .filter(|&(_, s)| s >= AMBANG)
                    .map(|(i, _)| i);
                let k = match terbaik {
                    Some(i) => {
                        let (cent, angg) = &mut kelompok[i];
                        let n = angg.len() as f32;
                        for (c, e) in cent.iter_mut().zip(&emb) {
                            *c = (*c * n + e) / (n + 1.0);
                        }
                        i
                    }
                    None => {
                        kelompok.push((emb, vec![]));
                        kelompok.len() - 1
                    }
                };
                kelompok[k].1.push((fi, wi));
                wajah.push(WajahFoto { bbox: w.bbox, kel: Some(k) });
            }
        }
        foto.push(Foto { path: p.clone(), wajah });
    }
    // urutkan kelompok dari yang terbesar, lalu perbarui nomor kelompok di tiap wajah
    let mut urut: Vec<usize> = (0..kelompok.len()).collect();
    urut.sort_by_key(|&i| std::cmp::Reverse(kelompok[i].1.len()));
    let mut baru = vec![0; kelompok.len()];
    for (b, &l) in urut.iter().enumerate() {
        baru[l] = b;
    }
    for f in &mut foto {
        for w in &mut f.wajah {
            w.kel = w.kel.map(|k| baru[k]);
        }
    }
    let mut lama: Vec<Option<(Vec<f32>, Vec<(usize, usize)>)>> = kelompok.into_iter().map(Some).collect();
    let kelompok = urut
        .iter()
        .map(|&l| {
            let (mut cent, anggota) = lama[l].take().unwrap();
            let n = cent.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
            cent.iter_mut().for_each(|v| *v /= n);
            Kelompok { cent, anggota, nama: None }
        })
        .collect();
    Hasil { foto, kelompok }
}

/// Nama dari wajah yang sudah pernah diberi nama, atau None kalau tidak ada yang cukup mirip.
pub fn kenali(cent: &[f32], contoh: &HashMap<String, Vec<Vec<f32>>>) -> Option<String> {
    let mut terbaik = None;
    let mut skor = AMBANG_KENAL;
    for (nama, cs) in contoh {
        for c in cs {
            let s = mirip(c, cent);
            if s >= skor {
                skor = s;
                terbaik = Some(nama.clone());
            }
        }
    }
    terbaik
}

/// Potongan wajah persegi (RGB) dengan sedikit ruang di sekitarnya.
pub fn potong(g: &Gambar, bbox: &[f32; 4], ukuran: usize) -> Gambar {
    let pad = (bbox[2] - bbox[0]) * 0.35;
    let cx = (bbox[0] + bbox[2]) / 2.0;
    let cy = (bbox[1] + bbox[3]) / 2.0;
    let sisi = (bbox[2] - bbox[0]).max(bbox[3] - bbox[1]) + pad * 2.0;
    let x1 = (cx - sisi / 2.0).max(0.0) as usize;
    let y1 = (cy - sisi / 2.0).max(0.0) as usize;
    let x2 = ((cx + sisi / 2.0) as usize).min(g.w).max(x1 + 1);
    let y2 = ((cy + sisi / 2.0) as usize).min(g.h).max(y1 + 1);
    let (w, h) = (x2 - x1, y2 - y1);
    let mut px = Vec::with_capacity(w * h * 3);
    for y in y1..y2 {
        px.extend_from_slice(&g.px[(y * g.w + x1) * 3..(y * g.w + x2) * 3]);
    }
    crate::wajah::ubah_ukuran(&Gambar { w, h, px }, ukuran, ukuran)
}

#[cfg(test)]
mod tes {
    use super::*;
    use half::f16;

    fn emb(arah: usize, geser: f32) -> Vec<f16> {
        let mut v = vec![0f32; 8];
        v[arah] = 1.0;
        v[(arah + 1) % 8] = geser;
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.iter().map(|x| f16::from_f32(x / n)).collect()
    }

    #[test]
    fn kelompok_urut_terbesar() {
        let w = |arah, geser| WajahSimpan { bbox: [0.0, 0.0, 100.0, 100.0], skor: 0.9, emb: emb(arah, geser) };
        let kecil = WajahSimpan { bbox: [0.0, 0.0, 10.0, 10.0], skor: 0.9, emb: emb(0, 0.0) };
        let mut cache = Cache::new();
        let daftar: Vec<PathBuf> = ["a.jpg", "b.jpg", "c.jpg"].iter().map(PathBuf::from).collect();
        cache.insert("a.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![w(0, 0.0), w(3, 0.0)] });
        cache.insert("b.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![w(3, 0.1), kecil] });
        cache.insert("c.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![w(3, 0.2)] });
        let h = kelompokkan(&daftar, &cache);
        assert_eq!(h.foto.len(), 3);
        assert_eq!(h.kelompok.len(), 2);
        assert_eq!(h.kelompok[0].anggota, vec![(0, 1), (1, 0), (2, 0)]); // arah 3: 3 wajah
        assert_eq!(h.kelompok[1].anggota, vec![(0, 0)]);
        assert_eq!(h.foto[0].wajah[1].kel, Some(0));
        assert_eq!(h.foto[1].wajah[1].kel, None); // terlalu kecil
        let contoh = HashMap::from([("Sari".to_string(), vec![h.kelompok[0].cent.clone()])]);
        assert_eq!(kenali(&h.kelompok[0].cent, &contoh).as_deref(), Some("Sari"));
        assert_eq!(kenali(&h.kelompok[1].cent, &contoh), None);
    }
}

