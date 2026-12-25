//! Memindai folder: cari semua foto, baca wajahnya (yang belum ada di cache), lalu kelompokkan wajah yang mirip.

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
// Wajah di bawah batas ini tetap ditampilkan, tapi sebagai kartu sendiri: sidiknya kurang bisa dipercaya untuk dikelompokkan.
pub const MIN_SKOR: f32 = 0.5; // skor deteksi wajah minimum untuk dikelompokkan
pub const MIN_LEBAR: f32 = 40.0; // lebar wajah minimum untuk dikelompokkan (foto dibaca setengah ukuran, jadi 80 piksel asli)
pub const AMBANG: f32 = 0.55; // kemiripan minimum untuk orang yang sama
pub const AMBANG_GABUNG: f32 = 0.60; // tahap 2: kelompok digabung kalau 3 pasang wajah terbaiknya rata-rata semirip ini
pub const AMBANG_KECIL: f32 = 0.65; // wajah kecil: lebih mudah salah, jadi harus lebih mirip untuk digabung
pub const KUALITAS_GABUNG: f32 = 0.72; // hanya wajah yang jelas (skor deteksi) yang dipakai untuk menggabung kelompok
// Yang ditampilkan untuk diberi nama: subjek utama (wajah jelas terbesar) dan orang di dekatnya.
const SKOR_JELAS: f32 = 0.7; // di bawah ini biasanya menoleh jauh, buram, atau bukan wajah
const LEBAR_JELAS: f32 = 20.0; // 40 piksel di foto asli
const RASIO_SUBJEK: f32 = 0.4; // lebar minimum dibanding wajah subjek utama

pub const AMBANG_KENAL: f32 = 0.55; // kemiripan minimum untuk mengisi nama otomatis

pub enum Pesan {
    Unduh(u64, u64),
    Progres(usize, usize),
    /// mengelompokkan wajah: (jumlah foto, bagian yang sudah selesai 0-1)
    Kelompok(usize, f32),
    /// memeriksa patung dan gambar: (foto ke berapa, jumlah foto)
    Periksa(usize, usize),
    Selesai(Box<Hasil>, Cache),
    Gagal(String),
}

pub struct WajahFoto {
    pub bbox: [f32; 4],
    pub kel: Option<usize>,
    /// orang latar, wajah tidak jelas, atau patung: hanya tampil kalau orangnya sudah bernama
    pub sembunyi: bool,
    /// pasti patung atau gambar: tidak ikut nama kartunya
    pub patung: bool,
}

pub struct Foto {
    pub path: PathBuf,
    pub wajah: Vec<WajahFoto>,
}

pub struct Kelompok {
    /// rata-rata sidik wajah; kosong = kartu satu wajah yang kurang jelas (tidak dicocokkan)
    pub cent: Vec<f32>,
    /// (indeks foto, indeks wajah)
    pub anggota: Vec<(usize, usize)>,
    pub nama: Option<String>,
    /// kebanyakan wajahnya tidak jelas (menoleh, dari belakang, bukan wajah): tidak menarik wajah kecil,
    /// dan nama yang diketik di satu foto tidak dipakai untuk seluruh kartu
    pub campur: bool,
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

/// `muat` menyiapkan mesin wajah; hanya dipanggil kalau ada foto yang perlu dibaca.
pub fn pindai(folder: &Path, muat: &dyn Fn() -> Result<Mesin, String>, contoh: &HashMap<String, Vec<Vec<f32>>>, kirim: &(dyn Fn(Pesan) + Sync), cache: &mut Cache) -> Result<Hasil, String> {
    let daftar = daftar_foto(folder);
    let kunci = |p: &Path| p.to_string_lossy().to_string();
    let perlu: Vec<(PathBuf, (u64, i64))> = daftar
        .iter()
        .filter_map(|p| Some((p.clone(), crate::data::sig(p)?)))
        .filter(|(p, s)| cache.get(&kunci(p)).is_none_or(|c| c.sig != *s))
        .collect();
    if !perlu.is_empty() {
        baca_wajah(&perlu, muat()?, kirim, cache)?;
    }
    let mut hasil = kelompok_tersimpan(&crate::data::folder_data().join("kelompok.bin"), &daftar, cache, kirim);
    // tanpa internet modelnya tidak bisa diunduh: patung belum tersaring, dicoba lagi lain kali
    let _ = periksa_patung(&hasil, contoh, kirim, cache);
    sembunyikan(&mut hasil, cache);
    Ok(hasil)
}

/// Wajah yang jelas (bukan terlalu kecil atau meragukan).
fn jelas(w: &WajahSimpan) -> bool {
    w.skor >= SKOR_JELAS && w.bbox[2] - w.bbox[0] >= LEBAR_JELAS
}

/// Tandai wajah yang bukan subjek utama atau orang di dekatnya.
fn sembunyikan(hasil: &mut Hasil, cache: &Cache) {
    for f in &mut hasil.foto {
        let Some(r) = cache.get(&f.path.to_string_lossy().to_string()) else { continue };
        let layak = |w: &WajahSimpan| jelas(w) && w.benda.is_none_or(|b| b < crate::patung::AMBANG_PATUNG);
        let lebar = |w: &WajahSimpan| w.bbox[2] - w.bbox[0];
        let utama = r.wajah.iter().filter(|w| layak(w)).map(lebar).fold(0.0, f32::max);
        for (w, s) in f.wajah.iter_mut().zip(&r.wajah) {
            w.sembunyi = !layak(s) || lebar(s) < RASIO_SUBJEK * utama;
            w.patung = s.benda.is_some_and(|b| b >= crate::patung::AMBANG_PASTI);
        }
    }
}

/// Periksa wajah yang jelas atau sudah bernama, dan belum pernah diperiksa: orang sungguhan atau patung/gambar?
fn periksa_patung(hasil: &Hasil, contoh: &HashMap<String, Vec<Vec<f32>>>, kirim: &(dyn Fn(Pesan) + Sync), cache: &mut Cache) -> Result<(), String> {
    use rayon::prelude::*;
    let bernama: Vec<bool> = hasil.kelompok.par_iter().map(|k| kenali(&k.cent, contoh).is_some()).collect();
    let perlu: Vec<(PathBuf, String, Vec<usize>)> = hasil
        .foto
        .iter()
        .filter_map(|f| {
            let kunci = f.path.to_string_lossy().to_string();
            let r = cache.get(&kunci)?;
            let wi: Vec<usize> = (0..r.wajah.len()).filter(|&i| r.wajah[i].benda.is_none() && (jelas(&r.wajah[i]) || f.wajah[i].kel.is_some_and(|k| bernama[k]))).collect();
            (!wi.is_empty()).then(|| (f.path.clone(), kunci, wi))
        })
        .collect();
    if perlu.is_empty() {
        return Ok(());
    }
    let mut mesin = crate::patung::Pemeriksa::muat(&|a, b| kirim(Pesan::Unduh(a, b)))?;
    const POTONG: usize = 16;
    let baca_bagian = |b: &[(PathBuf, String, Vec<usize>)], cache: &Cache| -> Vec<(usize, usize, image::RgbImage)> {
        b.par_iter()
            .enumerate()
            .filter_map(|(i, (p, kunci, wi))| {
                let (g, r) = (baca(p)?, &cache[kunci]);
                Some(wi.iter().map(|&w| (i, w, crate::patung::potongan(&g, &r.wajah[w].bbox))).collect::<Vec<_>>())
            })
            .flatten()
            .collect()
    };
    let bagian: Vec<_> = perlu.chunks(POTONG).collect();
    let mut siap = baca_bagian(bagian[0], cache);
    for (n, b) in bagian.iter().enumerate() {
        kirim(Pesan::Periksa(n * POTONG, perlu.len()));
        let (kini, gambar): (Vec<(usize, usize)>, Vec<image::RgbImage>) = siap.into_iter().map(|(i, w, g)| ((i, w), g)).unzip();
        let (berikut, nilai) = rayon::join(|| bagian.get(n + 1).map(|b| baca_bagian(b, cache)).unwrap_or_default(), || mesin.nilai(&gambar));
        for ((i, w), v) in kini.into_iter().zip(nilai?) {
            cache.get_mut(&b[i].1).unwrap().wajah[w].benda = Some(v);
        }
        siap = berikut;
        if n % 50 == 49 {
            let _ = simpan_cache(cache);
        }
    }
    simpan_cache(cache).map_err(|e| e.to_string())
}

/// Cari wajah dan sidiknya di foto-foto `perlu`, simpan ke cache.
fn baca_wajah(perlu: &[(PathBuf, (u64, i64))], mut mesin: Mesin, kirim: &(dyn Fn(Pesan) + Sync), cache: &mut Cache) -> Result<(), String> {
    let kunci = |p: &Path| p.to_string_lossy().to_string();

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
                for ((p, sig), g) in b.iter().zip(&gambar) {
                    n += 1;
                    kirim(Pesan::Progres(n, perlu.len()));
                    out.push(match g {
                        None => Rekaman { sig: *sig, gagal: true, wajah: vec![] },
                        Some(g) => Rekaman {
                            sig: *sig,
                            gagal: false,
                            wajah: mesin
                                .wajah(g, || crate::wajah::baca_penuh(p))?
                                .into_iter()
                                .map(|w| WajahSimpan { bbox: w.bbox, skor: w.skor, emb: w.emb.iter().map(|&v| half::f16::from_f32(v)).collect(), benda: None })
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
    simpan_cache(cache).map_err(|e| format!("Cache tidak bisa disimpan: {e}"))
}

/// Naikkan kalau aturan di `kelompokkan` berubah, supaya hasil yang tersimpan dihitung ulang.
const VERSI_KELOMPOK: u32 = 1;

/// (sidik isi, [(cent, anggota, campur)])
type Tersimpan = (u64, Vec<(Vec<f32>, Vec<(usize, usize)>, bool)>);

/// Sidik dari semua yang menentukan hasil pengelompokan: daftar foto dan wajah-wajahnya.
fn sidik_isi(daftar: &[PathBuf], cache: &Cache) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    VERSI_KELOMPOK.hash(&mut h);
    for p in daftar {
        p.hash(&mut h);
        let wajah = cache.get(&p.to_string_lossy().to_string()).map(|c| c.wajah.as_slice()).unwrap_or_default();
        wajah.len().hash(&mut h);
        for w in wajah {
            w.skor.to_bits().hash(&mut h);
            w.bbox.map(f32::to_bits).hash(&mut h);
            let e: Vec<u16> = w.emb.iter().map(|v| v.to_bits()).collect();
            e.hash(&mut h);
        }
    }
    h.finish()
}

/// Hasil pengelompokan yang tersimpan kalau foto dan wajahnya masih sama; kalau tidak, dihitung lalu disimpan.
fn kelompok_tersimpan(file: &Path, daftar: &[PathBuf], cache: &Cache, kirim: &(dyn Fn(Pesan) + Sync)) -> Hasil {
    kirim(Pesan::Kelompok(daftar.len(), 0.0));
    let sidik = sidik_isi(daftar, cache);
    let lama: Option<Tersimpan> = std::fs::read(file).ok().and_then(|b| bincode::deserialize(&b).ok());
    if let Some(h) = lama.filter(|l| l.0 == sidik).and_then(|l| susun_hasil(daftar, cache, l.1)) {
        return h;
    }
    let h = kelompokkan(daftar, cache, &|f| kirim(Pesan::Kelompok(daftar.len(), f)));
    let isi: Tersimpan = (sidik, h.kelompok.iter().map(|k| (k.cent.clone(), k.anggota.clone(), k.campur)).collect());
    if let Ok(b) = bincode::serialize(&isi) {
        let _ = crate::data::tulis_aman(file, &b);
    }
    h
}

/// None kalau nomor di file tidak cocok dengan fotonya (file rusak).
fn susun_hasil(daftar: &[PathBuf], cache: &Cache, isi: Vec<(Vec<f32>, Vec<(usize, usize)>, bool)>) -> Option<Hasil> {
    let mut foto: Vec<Foto> = daftar
        .iter()
        .map(|p| Foto {
            path: p.clone(),
            wajah: cache.get(&p.to_string_lossy().to_string()).map(|c| c.wajah.iter().map(|w| WajahFoto { bbox: w.bbox, kel: None, sembunyi: false, patung: false }).collect()).unwrap_or_default(),
        })
        .collect();
    let mut kelompok = vec![];
    for (k, (cent, anggota, campur)) in isi.into_iter().enumerate() {
        for &(fi, wi) in &anggota {
            foto.get_mut(fi)?.wajah.get_mut(wi)?.kel = Some(k);
        }
        kelompok.push(Kelompok { cent, anggota, nama: None, campur });
    }
    Some(Hasil { foto, kelompok })
}

/// Perkalian titik; dijumlah dalam 16 jalur supaya prosesor bisa menghitung beberapa angka sekaligus.
#[inline(always)]
fn titik_isi(a: &[f32], b: &[f32]) -> f32 {
    let mut j = [0f32; 16];
    let (ca, cb) = (a.chunks_exact(16), b.chunks_exact(16));
    let sisa: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(x, y)| x * y).sum();
    for (x, y) in ca.zip(cb) {
        for i in 0..16 {
            j[i] += x[i] * y[i];
        }
    }
    j.iter().sum::<f32>() + sisa
}

#[target_feature(enable = "avx2")]
fn titik_avx2(a: &[f32], b: &[f32]) -> f32 {
    titik_isi(a, b)
}

pub fn titik(a: &[f32], b: &[f32]) -> f32 {
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: dukungan AVX2 baru saja dicek
        unsafe { titik_avx2(a, b) }
    } else {
        titik_isi(a, b)
    }
}

fn norma(c: &[f32]) -> f32 {
    titik(c, c).sqrt() + 1e-9
}

fn mirip(cent: &[f32], emb: &[f32]) -> f32 {
    titik(cent, emb) / norma(cent)
}

/// Nomor kelompok yang rata-ratanya paling mirip dengan `emb`, kalau kemiripannya >= `ambang`.
fn terdekat(kelompok: &[(Vec<f32>, Vec<(usize, usize)>)], norma: &[f32], emb: &[f32], ambang: f32) -> Option<usize> {
    use rayon::prelude::*;
    kelompok
        .par_iter()
        .with_min_len(512)
        .zip(norma)
        .enumerate()
        .map(|(i, ((c, _), n))| (i, titik(c, emb) / n))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|&(_, s)| s >= ambang)
        .map(|(i, _)| i)
}

/// Perkiraan bagian waktu yang sudah lewat di akhir tiap tahap, untuk angka kemajuan.
const BAGIAN: [f32; 4] = [0.25, 0.35, 0.95, 0.96];

/// Wajah dari seluruh foto dikelompokkan: wajah masuk ke kelompok yang rata-ratanya paling mirip.
/// Kelompok diurutkan dari yang wajahnya paling banyak.
pub fn kelompokkan(daftar: &[PathBuf], cache: &Cache, lapor: &(dyn Fn(f32) + Sync)) -> Hasil {
    let mut norma_kel: Vec<f32> = vec![];
    let mut kelompok: Vec<(Vec<f32>, Vec<(usize, usize)>)> = vec![];
    let mut jangkar: Vec<Vec<Vec<f32>>> = vec![]; // wajah jelas per kelompok, untuk tahap penggabungan
    let mut kecil: Vec<(usize, usize, Vec<f32>)> = vec![]; // wajah kecil/kurang jelas, dikelompokkan di tahap 3
    let mut foto = vec![];
    for p in daftar {
        let fi = foto.len();
        if fi % 100 == 0 {
            lapor(BAGIAN[0] * fi as f32 / daftar.len() as f32);
        }
        let mut wajah = vec![];
        if let Some(c) = cache.get(&p.to_string_lossy().to_string()) {
            for (wi, w) in c.wajah.iter().enumerate() {
                if w.skor < MIN_SKOR || w.bbox[2] - w.bbox[0] < MIN_LEBAR {
                    kecil.push((fi, wi, w.emb.iter().map(|v| v.to_f32()).collect()));
                    wajah.push(WajahFoto { bbox: w.bbox, kel: None, sembunyi: false, patung: false });
                    continue;
                }
                let emb: Vec<f32> = w.emb.iter().map(|v| v.to_f32()).collect();
                let k = match terdekat(&kelompok, &norma_kel, &emb, AMBANG) {
                    Some(i) => {
                        let (cent, angg) = &mut kelompok[i];
                        let n = angg.len() as f32;
                        for (c, e) in cent.iter_mut().zip(&emb) {
                            *c = (*c * n + e) / (n + 1.0);
                        }
                        norma_kel[i] = norma(cent);
                        i
                    }
                    None => {
                        kelompok.push((emb.clone(), vec![]));
                        jangkar.push(vec![]);
                        norma_kel.push(norma(&emb));
                        kelompok.len() - 1
                    }
                };
                kelompok[k].1.push((fi, wi));
                if w.skor >= KUALITAS_GABUNG {
                    jangkar[k].push(emb);
                }
                wajah.push(WajahFoto { bbox: w.bbox, kel: Some(k), sembunyi: false, patung: false });
            }
        }
        foto.push(Foto { path: p.clone(), wajah });
    }
    // tahap 2: gabungkan kelompok yang ternyata orang yang sama (misalnya wajah menoleh/gelap yang membuat kartu baru)
    let induk = gabungkan(&mut kelompok, &mut jangkar, AMBANG_GABUNG, &|f| lapor(BAGIAN[0] + (BAGIAN[1] - BAGIAN[0]) * f));
    for f in &mut foto {
        for w in &mut f.wajah {
            w.kel = w.kel.map(|k| induk[k]);
        }
    }
    let mut pakai = vec![usize::MAX; kelompok.len()];
    let (mut sisa, mut sisa_jangkar) = (vec![], vec![]);
    for (i, (k, j)) in kelompok.into_iter().zip(jangkar).enumerate() {
        if !k.1.is_empty() {
            pakai[i] = sisa.len();
            sisa.push(k);
            sisa_jangkar.push(j);
        }
    }
    let mut kelompok = sisa;
    let jangkar = sisa_jangkar;
    for f in &mut foto {
        for w in &mut f.wajah {
            w.kel = w.kel.map(|k| pakai[k]);
        }
    }
    // tahap 3: wajah kecil masuk ke kartu orang yang cocok; yang tidak cocok dikelompokkan sesama wajah kecil.
    // Kelompok yang kebanyakan wajahnya tidak jelas (menoleh, dari belakang, bukan wajah) tidak boleh menarik wajah kecil.
    let mut campur: Vec<bool> = kelompok.iter().zip(&jangkar).map(|(k, j)| j.len() * 2 < k.1.len()).collect();
    {
        use rayon::prelude::*;
        let tujuan: Vec<Option<usize>> = kecil
            .par_iter()
            .map(|(_, _, e)| {
                kelompok
                    .iter()
                    .zip(&jangkar)
                    .enumerate()
                    .filter(|(i, _)| !campur[*i])
                    .map(|(i, (_, j))| (i, kemiripan_kelompok(std::slice::from_ref(e), j)))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .filter(|&(_, s)| s >= AMBANG_KECIL)
                    .map(|(i, _)| i)
            })
            .collect();
        lapor(BAGIAN[2]);
        let mut norma_kecil: Vec<f32> = vec![];
        let mut kel_kecil: Vec<(Vec<f32>, Vec<(usize, usize)>)> = vec![];
        let mut jangkar_kecil: Vec<Vec<Vec<f32>>> = vec![];
        for ((fi, wi, e), t) in kecil.into_iter().zip(tujuan) {
            if let Some(k) = t {
                kelompok[k].1.push((fi, wi));
                foto[fi].wajah[wi].kel = Some(k);
                continue;
            }
            let k = terdekat(&kel_kecil, &norma_kecil, &e, AMBANG_KECIL).unwrap_or_else(|| {
                kel_kecil.push((vec![0.0; e.len()], vec![]));
                jangkar_kecil.push(vec![]);
                norma_kecil.push(0.0);
                kel_kecil.len() - 1
            });
            let (cent, angg) = &mut kel_kecil[k];
            let n = angg.len() as f32;
            for (c, v) in cent.iter_mut().zip(&e) {
                *c = (*c * n + v) / (n + 1.0);
            }
            norma_kecil[k] = norma(cent);
            angg.push((fi, wi));
            jangkar_kecil[k].push(e);
        }
        lapor(BAGIAN[3]);
        gabungkan(&mut kel_kecil, &mut jangkar_kecil, AMBANG_KECIL, &|f| lapor(BAGIAN[3] + (1.0 - BAGIAN[3]) * f));
        for (mut c, angg) in kel_kecil.into_iter().filter(|k| !k.1.is_empty()) {
            if angg.len() == 1 {
                c.clear(); // satu wajah kecil saja: tetap "wajah kurang jelas", tidak dikenali otomatis
            }
            let k = kelompok.len();
            for &(fi, wi) in &angg {
                foto[fi].wajah[wi].kel = Some(k);
            }
            kelompok.push((c, angg));
            campur.push(false);
        }
    }
    // urutkan kelompok dari yang terbesar (yang wajahnya jelas lebih dulu), lalu perbarui nomor kelompok di tiap wajah
    let mut urut: Vec<usize> = (0..kelompok.len()).collect();
    urut.sort_by_key(|&i| (std::cmp::Reverse(kelompok[i].1.len()), kelompok[i].0.is_empty()));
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
            Kelompok { cent, anggota, nama: None, campur: campur[l] }
        })
        .collect();
    Hasil { foto, kelompok }
}

/// Tiga kemiripan tertinggi antara wajah jelas dua kelompok, urut turun (f32::MIN = pasangannya kurang dari tiga).
type Top3 = [f32; 3];

fn sisip(top: &mut Top3, s: f32) {
    if s > top[2] {
        top[2] = s;
        top.sort_by(|p, q| q.total_cmp(p));
    }
}

fn top3(a: &[Vec<f32>], b: &[Vec<f32>]) -> Top3 {
    let mut top = [f32::MIN; 3];
    for x in a {
        for y in b {
            sisip(&mut top, titik(x, y));
        }
    }
    top
}

/// Kemiripan dua kelompok: rata-rata 3 pasang wajah jelas yang paling mirip (lebih tahan wajah menoleh daripada rata-rata kelompok).
fn rata_top(top: &Top3) -> f32 {
    let n = top.iter().filter(|&&v| v > f32::MIN).count();
    if n == 0 { f32::MIN } else { top[..n].iter().sum::<f32>() / n as f32 }
}

fn kemiripan_kelompok(a: &[Vec<f32>], b: &[Vec<f32>]) -> f32 {
    rata_top(&top3(a, b))
}

/// Gabungkan pasangan kelompok paling mirip berulang kali selama kemiripannya >= `ambang`.
/// Kelompok yang digabung dikosongkan; hasilnya nomor kelompok baru untuk tiap nomor lama.
fn gabungkan(kelompok: &mut [(Vec<f32>, Vec<(usize, usize)>)], jangkar: &mut [Vec<Vec<f32>>], ambang: f32, lapor: &(dyn Fn(f32) + Sync)) -> Vec<usize> {
    use rayon::prelude::*;
    let n = kelompok.len();
    let mut induk: Vec<usize> = (0..n).collect();
    let rata = |c: &[f32]| {
        let m = c.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        c.iter().map(|v| v / m).collect::<Vec<f32>>()
    };
    let mut pusat: Vec<Vec<f32>> = kelompok.iter().map(|k| rata(&k.0)).collect();
    // pasangan calon: pusatnya cukup dekat (saringan murah), lalu dihitung teliti
    let dekat = |i: usize, j: usize, pusat: &[Vec<f32>], jangkar: &[Vec<Vec<f32>>]| j != i && !jangkar[i].is_empty() && !jangkar[j].is_empty() && titik(&pusat[i], &pusat[j]) >= 0.25;
    let sudah = std::sync::atomic::AtomicUsize::new(0);
    let separuh: Vec<Vec<(usize, Top3)>> = (0..n)
        .into_par_iter()
        .map(|i| {
            let s = sudah.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if s % 64 == 0 {
                lapor(s as f32 / n as f32);
            }
            // tiap pasangan cukup dihitung sekali
            (i + 1..n).filter(|&j| dekat(i, j, &pusat, jangkar)).map(|j| (j, top3(&jangkar[i], &jangkar[j]))).collect()
        })
        .collect();
    // top[i][j] = top[j][i]: diingat, supaya saat dua kelompok digabung pasangannya tidak dihitung dari awal
    let mut top: Vec<HashMap<usize, Top3>> = vec![HashMap::new(); n];
    let mut calon: Vec<Vec<(usize, f32)>> = vec![vec![]; n];
    for (i, b) in separuh.into_iter().enumerate() {
        for (j, t) in b {
            top[i].insert(j, t);
            top[j].insert(i, t);
            let s = rata_top(&t);
            if s >= ambang {
                calon[i].push((j, s));
            }
        }
    }
    loop {
        let terbaik = calon
            .iter()
            .enumerate()
            .flat_map(|(i, b)| b.iter().map(move |&(j, s)| (i, j, s)))
            .max_by(|a, b| a.2.total_cmp(&b.2));
        let Some((a, b, _)) = terbaik else { break };
        // yang nomornya lebih besar masuk ke yang lebih kecil
        let (i, j) = (a.min(b), a.max(b));
        let (ni, nj) = (kelompok[i].1.len() as f32, kelompok[j].1.len() as f32);
        let cj = std::mem::take(&mut kelompok[j].0);
        for (a, b) in kelompok[i].0.iter_mut().zip(&cj) {
            *a = (*a * ni + b * nj) / (ni + nj);
        }
        let aj = std::mem::take(&mut kelompok[j].1);
        kelompok[i].1.extend(aj);
        pusat[i] = rata(&kelompok[i].0);
        let (ti, tj) = (std::mem::take(&mut top[i]), std::mem::take(&mut top[j]));
        let baris: Vec<(usize, Top3)> = (0..n)
            .into_par_iter()
            .filter(|&k| k != j && dekat(i, k, &pusat, jangkar))
            .map(|k| {
                let mut t = ti.get(&k).copied().unwrap_or_else(|| top3(&jangkar[i], &jangkar[k]));
                for s in tj.get(&k).copied().unwrap_or_else(|| top3(&jangkar[j], &jangkar[k])) {
                    sisip(&mut t, s);
                }
                (k, t)
            })
            .collect();
        for &k in ti.keys().chain(tj.keys()) {
            top[k].remove(&i);
            top[k].remove(&j);
        }
        let jj = std::mem::take(&mut jangkar[j]);
        jangkar[i].extend(jj);
        for x in induk.iter_mut() {
            if *x == j {
                *x = i;
            }
        }
        calon[j].clear();
        for b in calon.iter_mut() {
            b.retain(|&(k, _)| k != j && k != i);
        }
        calon[i] = baris.iter().map(|(k, t)| (*k, rata_top(t))).filter(|&(_, s)| s >= ambang).collect();
        for &(k, t) in &baris {
            top[k].insert(i, t);
        }
        top[i] = baris.into_iter().collect();
    }
    induk
}

/// Nama dari wajah yang sudah pernah diberi nama, atau None kalau tidak ada yang cukup mirip.
pub fn kenali(cent: &[f32], contoh: &HashMap<String, Vec<Vec<f32>>>) -> Option<String> {
    if cent.is_empty() {
        return None;
    }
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
/// Seberapa luas sekitar wajah yang ikut dipotong (kali sisi terpanjang wajah).
const LUAS_POTONG: f32 = 1.7;

/// Potongan persegi di sekitar wajah, selalu di dalam foto: kalau wajah di tepi, potongannya digeser masuk
/// (wajah sedikit keluar dari tengah, tapi gambar tidak pernah kosong atau gepeng).
pub fn potong(g: &Gambar, bbox: &[f32; 4], ukuran: usize) -> Gambar {
    let cx = (bbox[0] + bbox[2]) / 2.0;
    let cy = (bbox[1] + bbox[3]) / 2.0;
    let s = (((bbox[2] - bbox[0]).max(bbox[3] - bbox[1]) * LUAS_POTONG) as usize).clamp(1, g.w.min(g.h));
    let x1 = (cx - s as f32 / 2.0).clamp(0.0, (g.w - s) as f32) as usize;
    let y1 = (cy - s as f32 / 2.0).clamp(0.0, (g.h - s) as f32) as usize;
    let mut px = Vec::with_capacity(s * s * 3);
    for y in y1..y1 + s {
        px.extend_from_slice(&g.px[(y * g.w + x1) * 3..(y * g.w + x1 + s) * 3]);
    }
    crate::wajah::ubah_ukuran(&Gambar { w: s, h: s, px }, ukuran, ukuran)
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
        let w = |arah, geser| WajahSimpan { bbox: [0.0, 0.0, 100.0, 100.0], skor: 0.9, emb: emb(arah, geser), benda: None };
        let kecil = WajahSimpan { bbox: [0.0, 0.0, 10.0, 10.0], skor: 0.9, emb: emb(0, 0.0), benda: None };
        let mut cache = Cache::new();
        let daftar: Vec<PathBuf> = ["a.jpg", "b.jpg", "c.jpg", "d.jpg"].iter().map(PathBuf::from).collect();
        cache.insert("d.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![WajahSimpan { bbox: [0.0, 0.0, 10.0, 10.0], skor: 0.9, emb: emb(6, 0.0), benda: None }] });
        cache.insert("a.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![w(0, 0.0), w(3, 0.0)] });
        cache.insert("b.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![w(3, 0.1), kecil] });
        cache.insert("c.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![w(3, 0.2)] });
        let h = kelompokkan(&daftar, &cache, &|_| {});
        assert_eq!(h.foto.len(), 4);
        assert_eq!(h.kelompok.len(), 3);
        assert_eq!(h.kelompok[0].anggota, vec![(0, 1), (1, 0), (2, 0)]); // arah 3: 3 wajah
        assert_eq!(h.kelompok[1].anggota, vec![(0, 0), (1, 1)]); // wajah kecil ikut ke orang yang mirip
        assert_eq!(h.foto[0].wajah[1].kel, Some(0));
        assert_eq!(h.foto[1].wajah[1].kel, Some(1));
        // wajah kecil yang tidak mirip siapa pun: kartu sendiri tanpa sidik, tidak dikenali otomatis
        assert_eq!(h.foto[3].wajah[0].kel, Some(2));
        assert!(h.kelompok[2].cent.is_empty());
        assert_eq!(kenali(&h.kelompok[2].cent, &HashMap::from([("Sari".to_string(), vec![h.kelompok[0].cent.clone()])])), None);
        let contoh = HashMap::from([("Sari".to_string(), vec![h.kelompok[0].cent.clone()])]);
        assert_eq!(kenali(&h.kelompok[0].cent, &contoh).as_deref(), Some("Sari"));
        assert_eq!(kenali(&h.kelompok[1].cent, &contoh), None);
    }

    #[test]
    fn kelompok_mirip_digabung() {
        let v = |a: usize, g: f32| emb(a, g).iter().map(|x| x.to_f32()).collect::<Vec<f32>>();
        // A dan B: orang sama (kemiripan ~0.65), C orang lain, D tanpa wajah jelas (tidak ikut digabung)
        let mut kel = vec![(v(0, 0.0), vec![(0, 0)]), (v(0, 1.1), vec![(1, 0), (2, 0)]), (v(5, 0.0), vec![(3, 0)]), (v(0, 0.0), vec![(4, 0)])];
        let mut jangkar = vec![vec![v(0, 0.0)], vec![v(0, 1.1), v(0, 1.2)], vec![v(5, 0.0)], vec![]];
        let induk = gabungkan(&mut kel, &mut jangkar, AMBANG_GABUNG, &|_| {});
        assert_eq!(induk, vec![0, 0, 2, 3]);
        assert_eq!(kel[0].1, vec![(0, 0), (1, 0), (2, 0)]);
        assert!(kel[1].1.is_empty());
        assert_eq!(kel[3].1, vec![(4, 0)]);
    }
}


#[cfg(test)]
mod tes_potong {
    use super::*;

    #[test]
    fn potong_di_tepi_tetap_penuh() {
        // gambar 100x60: kiri hitam, kanan putih; wajah menempel tepi kiri atas
        let mut px = vec![0u8; 100 * 60 * 3];
        for y in 0..60 {
            for x in 50..100 {
                px[(y * 100 + x) * 3..(y * 100 + x) * 3 + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        let g = Gambar { w: 100, h: 60, px };
        let h = potong(&g, &[0.0, 0.0, 20.0, 20.0], 10);
        assert_eq!((h.w, h.h), (10, 10));
        assert!(h.px.iter().all(|&v| v == 0)); // tetap dari foto (hitam), bukan warna isian
        // wajah lebih besar dari foto: potongan menciut ke sisi terpendek foto
        let h = potong(&g, &[10.0, 10.0, 90.0, 50.0], 8);
        assert_eq!((h.w, h.h), (8, 8));
    }
}

#[cfg(test)]
mod tes_tersimpan {
    use super::*;

    fn ringkas(h: &Hasil) -> String {
        h.kelompok.iter().map(|k| format!("{:?} {} {}\n", k.anggota, k.campur, k.cent.len())).collect()
    }

    #[test]
    fn kelompok_dipakai_ulang_selama_isinya_sama() {
        let file = std::env::temp_dir().join(format!("tw-kelompok-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let wajah = |i: usize| WajahSimpan { bbox: [0.0, 0.0, 90.0, 90.0], skor: 0.9, emb: (0..32).map(|j| half::f16::from_f32((i == j) as u8 as f32)).collect(), benda: None };
        let mut cache = Cache::new();
        for (nama, i) in [("a.jpg", 0), ("b.jpg", 1), ("c.jpg", 0)] {
            cache.insert(nama.into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![wajah(i)] });
        }
        let daftar: Vec<PathBuf> = ["a.jpg", "b.jpg", "c.jpg"].map(PathBuf::from).to_vec();
        let hitung = |cache: &Cache, daftar: &[PathBuf]| {
            let n = std::sync::atomic::AtomicUsize::new(0);
            let h = kelompok_tersimpan(&file, daftar, cache, &|_| {
                n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            });
            (h, n.into_inner() > 1) // laporan pertama selalu ada; lebih dari itu berarti dihitung
        };
        let (awal, dihitung) = hitung(&cache, &daftar);
        assert!(dihitung && awal.kelompok.len() == 2);
        // tag ditulis: ukuran/waktu file berubah, wajahnya sama
        cache.get_mut("a.jpg").unwrap().sig = (2, 2);
        let (lagi, dihitung) = hitung(&cache, &daftar);
        assert!(!dihitung && ringkas(&awal) == ringkas(&lagi));
        for (x, y) in awal.foto.iter().zip(&lagi.foto) {
            assert_eq!((&x.path, x.wajah[0].kel), (&y.path, y.wajah[0].kel));
        }
        // foto berkurang, wajah berubah, atau file rusak: dihitung lagi
        assert!(hitung(&cache, &daftar[..2]).1);
        cache.get_mut("c.jpg").unwrap().wajah = vec![wajah(2)];
        let (h, dihitung) = hitung(&cache, &daftar);
        assert!(dihitung && h.kelompok.len() == 3);
        std::fs::write(&file, b"rusak").unwrap();
        assert!(hitung(&cache, &daftar).1);
        let _ = std::fs::remove_file(&file);
    }

    /// Ukur dengan data sungguhan: TW_DATA=<salinan data> TW_KELUAR=<hasil.txt>, `cargo test --release ukur -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn ukur() {
        let folder = crate::data::Simpanan::muat().folder.unwrap();
        let cache = crate::data::muat_cache();
        let mut daftar: Vec<PathBuf> = cache.keys().map(PathBuf::from).filter(|p| p.starts_with(&folder)).collect();
        daftar.sort();
        let t = std::time::Instant::now();
        let h = kelompokkan(&daftar, &cache, &|f| println!("{:.0}% {:?}", f * 100.0, t.elapsed()));
        println!("U kelompokkan {:?} kartu={}", t.elapsed(), h.kelompok.len());
        std::fs::write(std::env::var("TW_KELUAR").unwrap(), ringkas(&h)).unwrap();
        for i in 0..2 {
            let t = std::time::Instant::now();
            let h = kelompok_tersimpan(&crate::data::folder_data().join("kelompok.bin"), &daftar, &cache, &|_| {});
            println!("U tersimpan ke-{i} {:?} kartu={}", t.elapsed(), h.kelompok.len());
        }
    }
}

#[cfg(test)]
mod tes_subjek {
    use super::*;

    #[test]
    fn hanya_subjek_utama_dan_yang_dekat() {
        let w = |lebar: f32, skor, benda| WajahSimpan { bbox: [0.0, 0.0, lebar, lebar], skor, emb: vec![], benda };
        // subjek, teman di sebelah, orang latar, wajah meragukan, patung besar
        let wajah = vec![w(100.0, 0.9, Some(0.5)), w(45.0, 0.8, None), w(30.0, 0.9, None), w(90.0, 0.6, None), w(300.0, 0.8, Some(9.9))];
        let foto = |n: usize| Foto { path: "a.jpg".into(), wajah: (0..n).map(|_| WajahFoto { bbox: [0.0; 4], kel: Some(0), sembunyi: false, patung: false }).collect() };
        let mut hasil = Hasil { foto: vec![foto(5)], kelompok: vec![] };
        let cache = Cache::from([("a.jpg".to_string(), Rekaman { sig: (0, 0), gagal: false, wajah })]);
        sembunyikan(&mut hasil, &cache);
        assert_eq!(hasil.foto[0].wajah.iter().map(|w| w.sembunyi).collect::<Vec<_>>(), [false, false, true, true, true]);
    }
}
