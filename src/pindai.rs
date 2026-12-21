//! Memindai folder: cari semua foto, baca wajah dan badan orangnya (yang belum ada di cache), lalu kelompokkan wajah yang mirip.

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
/// Badan orang lebih pendek dari bagian ini (dari tinggi foto) dianggap orang lewat di kejauhan dan tidak ditampilkan.
pub const MIN_TINGGI_ORANG: f32 = 0.2;
pub const AMBANG: f32 = 0.45; // kemiripan minimum untuk orang yang sama
pub const AMBANG_GABUNG: f32 = 0.42; // tahap 2: kelompok digabung kalau 3 pasang wajah terbaiknya rata-rata semirip ini
pub const AMBANG_KECIL: f32 = 0.55; // wajah kecil: lebih mudah salah, jadi harus lebih mirip untuk digabung
pub const KUALITAS_GABUNG: f32 = 0.72; // hanya wajah yang jelas (skor deteksi) yang dipakai untuk menggabung kelompok
pub const AMBANG_KENAL: f32 = 0.50; // kemiripan minimum untuk mengisi nama otomatis

pub enum Pesan {
    Unduh(u64, u64),
    Progres(usize, usize),
    Selesai(Box<Hasil>, Cache),
    Gagal(String),
}

pub struct WajahFoto {
    pub bbox: [f32; 4],
    pub kel: Option<usize>,
    /// badan orang yang wajahnya tidak terlihat
    pub badan: bool,
}

pub struct Foto {
    pub path: PathBuf,
    pub wajah: Vec<WajahFoto>,
}

pub struct Kelompok {
    /// rata-rata sidik wajah; kosong = kartu satu wajah yang kurang jelas atau badan tanpa wajah (tidak dicocokkan)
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
                        Some(g) => {
                            let wajah = mesin.wajah(g)?;
                            // badan orang yang tidak memuat wajah mana pun = orang yang wajahnya tidak terlihat
                            let badan: Vec<_> = mesin
                                .orang(g)?
                                .into_iter()
                                .filter(|b| b.bbox[3] - b.bbox[1] >= g.h as f32 * MIN_TINGGI_ORANG)
                                .filter(|b| {
                                    !wajah.iter().any(|w| {
                                        let (x, y) = ((w.bbox[0] + w.bbox[2]) / 2.0, (w.bbox[1] + w.bbox[3]) / 2.0);
                                        x >= b.bbox[0] && x <= b.bbox[2] && y >= b.bbox[1] && y <= b.bbox[3]
                                    })
                                })
                                .collect();
                            Rekaman {
                                sig: *sig,
                                gagal: false,
                                wajah: wajah
                                    .into_iter()
                                    .chain(badan)
                                    .map(|w| WajahSimpan { bbox: w.bbox, skor: w.skor, emb: w.emb.iter().map(|&v| half::f16::from_f32(v)).collect() })
                                    .collect(),
                            }
                        }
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
    let mut jangkar: Vec<Vec<Vec<f32>>> = vec![]; // wajah jelas per kelompok, untuk tahap penggabungan
    let mut kecil: Vec<(usize, usize, Vec<f32>)> = vec![]; // wajah kecil/kurang jelas, dikelompokkan di tahap 3
    let mut foto = vec![];
    for p in daftar {
        let fi = foto.len();
        let mut wajah = vec![];
        if let Some(c) = cache.get(&p.to_string_lossy().to_string()) {
            for (wi, w) in c.wajah.iter().enumerate() {
                let badan = w.emb.is_empty();
                if badan {
                    // tetap ditampilkan sebagai kartu sendiri, supaya bisa diberi nama
                    kelompok.push((vec![], vec![(fi, wi)]));
                    jangkar.push(vec![]);
                    wajah.push(WajahFoto { bbox: w.bbox, kel: Some(kelompok.len() - 1), badan });
                    continue;
                }
                if w.skor < MIN_SKOR || w.bbox[2] - w.bbox[0] < MIN_LEBAR {
                    kecil.push((fi, wi, w.emb.iter().map(|v| v.to_f32()).collect()));
                    wajah.push(WajahFoto { bbox: w.bbox, kel: None, badan: false });
                    continue;
                }
                let emb: Vec<f32> = w.emb.iter().map(|v| v.to_f32()).collect();
                let terbaik = kelompok
                    .iter()
                    .enumerate()
                    .filter(|(_, (c, _))| !c.is_empty())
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
                        kelompok.push((emb.clone(), vec![]));
                        jangkar.push(vec![]);
                        kelompok.len() - 1
                    }
                };
                kelompok[k].1.push((fi, wi));
                if w.skor >= KUALITAS_GABUNG {
                    jangkar[k].push(emb);
                }
                wajah.push(WajahFoto { bbox: w.bbox, kel: Some(k), badan: false });
            }
        }
        foto.push(Foto { path: p.clone(), wajah });
    }
    // tahap 2: gabungkan kelompok yang ternyata orang yang sama (misalnya wajah menoleh/gelap yang membuat kartu baru)
    let induk = gabungkan(&mut kelompok, &mut jangkar, AMBANG_GABUNG);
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
    {
        use rayon::prelude::*;
        let tujuan: Vec<Option<usize>> = kecil
            .par_iter()
            .map(|(_, _, e)| {
                let satu = [e.clone()];
                kelompok
                    .iter()
                    .zip(&jangkar)
                    .enumerate()
                    .filter(|(_, (k, j))| !j.is_empty() && j.len() * 2 >= k.1.len())
                    .map(|(i, (_, j))| (i, kemiripan_kelompok(&satu, j)))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .filter(|&(_, s)| s >= AMBANG_KECIL)
                    .map(|(i, _)| i)
            })
            .collect();
        let mut kel_kecil: Vec<(Vec<f32>, Vec<(usize, usize)>)> = vec![];
        let mut jangkar_kecil: Vec<Vec<Vec<f32>>> = vec![];
        for ((fi, wi, e), t) in kecil.into_iter().zip(tujuan) {
            if let Some(k) = t {
                kelompok[k].1.push((fi, wi));
                foto[fi].wajah[wi].kel = Some(k);
                continue;
            }
            let terbaik = kel_kecil
                .iter()
                .enumerate()
                .map(|(i, (c, _))| (i, mirip(c, &e)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .filter(|&(_, s)| s >= AMBANG_KECIL)
                .map(|(i, _)| i);
            let k = terbaik.unwrap_or_else(|| {
                kel_kecil.push((vec![0.0; e.len()], vec![]));
                jangkar_kecil.push(vec![]);
                kel_kecil.len() - 1
            });
            let (cent, angg) = &mut kel_kecil[k];
            let n = angg.len() as f32;
            for (c, v) in cent.iter_mut().zip(&e) {
                *c = (*c * n + v) / (n + 1.0);
            }
            angg.push((fi, wi));
            jangkar_kecil[k].push(e);
        }
        gabungkan(&mut kel_kecil, &mut jangkar_kecil, AMBANG_KECIL);
        for (mut c, angg) in kel_kecil.into_iter().filter(|k| !k.1.is_empty()) {
            if angg.len() == 1 {
                c.clear(); // satu wajah kecil saja: tetap "wajah kurang jelas", tidak dikenali otomatis
            }
            let k = kelompok.len();
            for &(fi, wi) in &angg {
                foto[fi].wajah[wi].kel = Some(k);
            }
            kelompok.push((c, angg));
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
            Kelompok { cent, anggota, nama: None }
        })
        .collect();
    Hasil { foto, kelompok }
}

/// Kemiripan dua kelompok: rata-rata 3 pasang wajah jelas yang paling mirip (lebih tahan wajah menoleh daripada rata-rata kelompok).
fn kemiripan_kelompok(a: &[Vec<f32>], b: &[Vec<f32>]) -> f32 {
    let mut top = [f32::MIN; 3];
    for x in a {
        for y in b {
            let s: f32 = x.iter().zip(y).map(|(p, q)| p * q).sum();
            if s > top[2] {
                top[2] = s;
                top.sort_by(|p, q| q.total_cmp(p));
            }
        }
    }
    let n = (a.len() * b.len()).min(3);
    if n == 0 { f32::MIN } else { top[..n].iter().sum::<f32>() / n as f32 }
}

/// Gabungkan pasangan kelompok paling mirip berulang kali selama kemiripannya >= `ambang`.
/// Kelompok yang digabung dikosongkan; hasilnya nomor kelompok baru untuk tiap nomor lama.
fn gabungkan(kelompok: &mut [(Vec<f32>, Vec<(usize, usize)>)], jangkar: &mut [Vec<Vec<f32>>], ambang: f32) -> Vec<usize> {
    use rayon::prelude::*;
    let n = kelompok.len();
    let mut induk: Vec<usize> = (0..n).collect();
    let rata = |c: &[f32]| {
        let m = c.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        c.iter().map(|v| v / m).collect::<Vec<f32>>()
    };
    let mut pusat: Vec<Vec<f32>> = kelompok.iter().map(|k| rata(&k.0)).collect();
    // pasangan calon: pusatnya cukup dekat (saringan murah), lalu dihitung teliti
    let skor_baris = |i: usize, pusat: &[Vec<f32>], jangkar: &[Vec<Vec<f32>>]| -> Vec<(usize, f32)> {
        if jangkar[i].is_empty() {
            return vec![];
        }
        (0..pusat.len())
            .into_par_iter()
            .filter(|&j| j != i && !jangkar[j].is_empty() && pusat[i].iter().zip(&pusat[j]).map(|(p, q)| p * q).sum::<f32>() >= 0.25)
            .map(|j| (j, kemiripan_kelompok(&jangkar[i], &jangkar[j])))
            .filter(|&(_, s)| s >= ambang)
            .collect()
    };
    let mut calon: Vec<Vec<(usize, f32)>> = (0..n).into_par_iter().map(|i| skor_baris(i, &pusat, jangkar)).collect();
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
        let jj = std::mem::take(&mut jangkar[j]);
        jangkar[i].extend(jj);
        pusat[i] = rata(&kelompok[i].0);
        for x in induk.iter_mut() {
            if *x == j {
                *x = i;
            }
        }
        calon[j].clear();
        for b in calon.iter_mut() {
            b.retain(|&(k, _)| k != j && k != i);
        }
        calon[i] = skor_baris(i, &pusat, jangkar);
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
        let w = |arah, geser| WajahSimpan { bbox: [0.0, 0.0, 100.0, 100.0], skor: 0.9, emb: emb(arah, geser) };
        let kecil = WajahSimpan { bbox: [0.0, 0.0, 10.0, 10.0], skor: 0.9, emb: emb(0, 0.0) };
        let mut cache = Cache::new();
        let daftar: Vec<PathBuf> = ["a.jpg", "b.jpg", "c.jpg", "d.jpg"].iter().map(PathBuf::from).collect();
        cache.insert("d.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![WajahSimpan { bbox: [0.0, 0.0, 10.0, 10.0], skor: 0.9, emb: emb(6, 0.0) }] });
        cache.insert("a.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![w(0, 0.0), w(3, 0.0)] });
        cache.insert("b.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![w(3, 0.1), kecil] });
        cache.insert("c.jpg".into(), Rekaman { sig: (1, 1), gagal: false, wajah: vec![w(3, 0.2)] });
        let h = kelompokkan(&daftar, &cache);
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
        // A dan B: orang sama (kemiripan ~0.6), C orang lain, D tanpa wajah jelas (tidak ikut digabung)
        let mut kel = vec![(v(0, 0.0), vec![(0, 0)]), (v(0, 1.3), vec![(1, 0), (2, 0)]), (v(5, 0.0), vec![(3, 0)]), (v(0, 0.0), vec![(4, 0)])];
        let mut jangkar = vec![vec![v(0, 0.0)], vec![v(0, 1.3), v(0, 1.4)], vec![v(5, 0.0)], vec![]];
        let induk = gabungkan(&mut kel, &mut jangkar, AMBANG_GABUNG);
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
