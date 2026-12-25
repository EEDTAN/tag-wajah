//! Mesin wajah: membaca foto, mendeteksi wajah (SCRFD det_10g) dan membuat sidik wajah (ArcFace w600k_r50).
//! Hitungannya meniru insightface buffalo_l supaya hasilnya sama dengan versi Python.

use std::path::{Path, PathBuf};

use ort::session::Session;
use ort::value::Tensor;

/// Gambar RGB 8-bit.
#[derive(Clone)]
pub struct Gambar {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Gambar {
    fn ambil(&self, x: usize, y: usize, c: usize) -> f32 {
        self.px[(y * self.w + x) * 3 + c] as f32
    }
}

/// Foto dibaca setengah ukuran (JPEG langsung didecode kecil, jauh lebih cepat), sudah diputar sesuai EXIF.
pub fn baca(path: &Path) -> Option<Gambar> {
    baca_minimal(path, 0)
}

/// Seperti `baca`, tapi JPEG langsung dibaca kecil (sisi pendek minimal `sisi` piksel) supaya jauh lebih cepat.
/// `sisi` = 0 berarti setengah ukuran asli, seperti `baca`.
pub fn baca_minimal(path: &Path, sisi: u16) -> Option<Gambar> {
    baca_inti(path, sisi, 2)
}

/// Foto ukuran asli (foto sangat besar tetap dibagi dua supaya memori cukup), untuk sidik wajah yang kecil.
pub fn baca_penuh(path: &Path) -> Option<Gambar> {
    baca_inti(path, 0, 1)
}

/// `bagi`: 1 = ukuran asli, 2 = setengah. `sisi` > 0 menggantikan `bagi` untuk JPEG.
fn baca_inti(path: &Path, sisi: u16, bagi: u32) -> Option<Gambar> {
    let data = std::fs::read(path).ok()?;
    if data.starts_with(&[0xFF, 0xD8]) {
        return Some(putar(baca_jpeg(&data, sisi, bagi)?, orientasi(&data)));
    }
    match baca_lain(&data, bagi) {
        Some(g) => Some(putar(g, orientasi(&data))),
        None => baca_wic(&data, bagi).map(|(g, o)| putar(g, o)),
    }
}

/// Sisi terpanjang foto "ukuran asli" paling besar sekitar ini; di atasnya dibagi dua (foto 50 MP makan 150 MB memori).
const SISI_PENUH_MAKS: u32 = 5000;

fn bagi_aman(w: u32, h: u32, bagi: u32) -> u32 {
    if bagi == 1 && w.max(h) > SISI_PENUH_MAKS { 2 } else { bagi }
}

fn baca_jpeg(data: &[u8], sisi: u16, bagi: u32) -> Option<Gambar> {
    let mut d = jpeg_decoder::Decoder::new(std::io::Cursor::new(data));
    d.read_info().ok()?;
    let info = d.info()?;
    let (w0, h0) = (info.width, info.height);
    let (w, h) = if sisi == 0 {
        let b = bagi_aman(w0 as u32, h0 as u32, bagi) as u16;
        d.scale(w0.div_ceil(b), h0.div_ceil(b)).ok()?
    } else {
        // jaga perbandingan: sisi pendek minimal `sisi`
        let k = sisi as f32 / w0.min(h0).max(1) as f32;
        d.scale(((w0 as f32 * k).ceil() as u16).min(w0), ((h0 as f32 * k).ceil() as u16).min(h0)).ok()?
    };
    let raw = d.decode().ok()?;
    let (w, h) = (w as usize, h as usize);
    let px = match d.info()?.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => raw,
        jpeg_decoder::PixelFormat::L8 => raw.iter().flat_map(|&v| [v, v, v]).collect(),
        jpeg_decoder::PixelFormat::L16 => raw.chunks(2).flat_map(|v| [v[0], v[0], v[0]]).collect(),
        jpeg_decoder::PixelFormat::CMYK32 => raw
            .chunks(4)
            .flat_map(|p| {
                let k = 255 - p[3] as u32;
                [p[0], p[1], p[2]].map(|c| ((255 - c as u32) * k / 255) as u8)
            })
            .collect(),
    };
    (px.len() == w * h * 3).then_some(Gambar { w, h, px })
}

fn baca_lain(data: &[u8], bagi: u32) -> Option<Gambar> {
    let im = image::load_from_memory(data).ok()?.to_rgb8();
    let b = bagi_aman(im.width(), im.height(), bagi) as usize;
    let g = Gambar { w: im.width() as usize, h: im.height() as usize, px: im.into_raw() };
    if b == 1 {
        return Some(g);
    }
    let (w, h) = (g.w.div_ceil(b).max(1), g.h.div_ceil(b).max(1));
    Some(ubah_ukuran(&g, w, h))
}

/// HEIC dan format lain yang tidak dikenal crate `image`: dibaca lewat pembaca gambar bawaan Windows (WIC).
/// Hasilnya belum diputar; nilai orientasinya ikut dikembalikan.
fn baca_wic(data: &[u8], bagi: u32) -> Option<(Gambar, u32)> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    unsafe {
        // ponytail: COM tidak pernah di-uninit di thread rayon; aman karena thread-nya hidup sepanjang aplikasi
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        // dibaca dari memori, bukan dari file: file tidak terkunci saat tag sedang ditulis
        let st = f.CreateStream().ok()?;
        st.InitializeFromMemory(data).ok()?;
        let dec = f.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let (mut w0, mut h0) = (0, 0);
        fr.GetSize(&mut w0, &mut h0).ok()?;
        let b = bagi_aman(w0, h0, bagi);
        let (w, h) = (w0.div_ceil(b).max(1), h0.div_ceil(b).max(1));
        let kecil = f.CreateBitmapScaler().ok()?;
        kecil.Initialize(&fr, w, h, WICBitmapInterpolationModeFant).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&kecil, &GUID_WICPixelFormat24bppRGB, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; (w * h * 3) as usize];
        conv.CopyPixels(std::ptr::null(), w * 3, &mut px).ok()?;
        let mut v = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
        let o = fr
            .GetMetadataQueryReader()
            .and_then(|q| q.GetMetadataByName(windows::core::w!("System.Photo.Orientation"), &mut v))
            .and_then(|_| windows::Win32::System::Com::StructuredStorage::PropVariantToUInt16(&v))
            .map_or(1, u32::from);
        Some((Gambar { w: w as usize, h: h as usize, px }, o))
    }
}

/// Nilai orientasi EXIF (1 = normal).
pub fn orientasi(data: &[u8]) -> u32 {
    exif::Reader::new()
        .read_from_container(&mut std::io::Cursor::new(data))
        .ok()
        .and_then(|e| e.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0)))
        .unwrap_or(1)
}

/// Putar/cerminkan gambar sesuai orientasi EXIF.
pub fn putar(g: Gambar, o: u32) -> Gambar {
    if !(2..=8).contains(&o) {
        return g;
    }
    let tukar = o >= 5;
    let (w, h) = if tukar { (g.h, g.w) } else { (g.w, g.h) };
    let mut px = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            // titik (x, y) di gambar hasil berasal dari (sx, sy) di gambar asli
            let (sx, sy) = match o {
                2 => (g.w - 1 - x, y),
                3 => (g.w - 1 - x, g.h - 1 - y),
                4 => (x, g.h - 1 - y),
                5 => (y, x),
                6 => (y, g.h - 1 - x),
                7 => (g.w - 1 - y, g.h - 1 - x),
                _ => (g.w - 1 - y, x),
            };
            let s = (sy * g.w + sx) * 3;
            px[(y * w + x) * 3..][..3].copy_from_slice(&g.px[s..s + 3]);
        }
    }
    Gambar { w, h, px }
}

/// Perkecil/perbesar bilinear, sama seperti cv2.resize INTER_LINEAR.
pub fn ubah_ukuran(g: &Gambar, w: usize, h: usize) -> Gambar {
    let (sx, sy) = (g.w as f32 / w as f32, g.h as f32 / h as f32);
    let peta = |n: usize, s: f32, maks: usize| -> Vec<(usize, usize, f32)> {
        (0..n)
            .map(|i| {
                let f = ((i as f32 + 0.5) * s - 0.5).max(0.0);
                let a = (f as usize).min(maks - 1);
                let b = (a + 1).min(maks - 1);
                (a, b, f - a as f32)
            })
            .collect()
    };
    let (px_, py_) = (peta(w, sx, g.w), peta(h, sy, g.h));
    let mut px = vec![0u8; w * h * 3];
    for (y, &(y0, y1, fy)) in py_.iter().enumerate() {
        for (x, &(x0, x1, fx)) in px_.iter().enumerate() {
            for c in 0..3 {
                let atas = g.ambil(x0, y0, c) * (1.0 - fx) + g.ambil(x1, y0, c) * fx;
                let bawah = g.ambil(x0, y1, c) * (1.0 - fx) + g.ambil(x1, y1, c) * fx;
                px[(y * w + x) * 3 + c] = (atas * (1.0 - fy) + bawah * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Gambar { w, h, px }
}

pub struct Wajah {
    pub bbox: [f32; 4],
    pub skor: f32,
    pub kps: [[f32; 2]; 5],
    pub emb: Vec<f32>, // sudah dinormalkan (panjang 1)
    pub mutu: crate::data::Mutu,
}

pub const FILE_MODEL: [&str; 2] = ["det_10g.onnx", "w600k_r50.onnx"];
/// Dua ukuran: 640 untuk wajah besar, 1024 untuk wajah kecil di foto ramai.
const UKURAN_DET: [usize; 2] = [640, 1024];
/// jumlah gambar wajah (asli + cermin) yang dibuat sidiknya dalam satu kali jalan di kartu grafis
const SIDIK_SEKALIGUS: usize = 8;
/// Tepi hitam di sekeliling foto (bagian sisi terpanjang), supaya wajah yang terpotong pinggir foto tetap terdeteksi.
const TEPI_DET: f32 = 0.1;
const AMBANG_DET: f32 = 0.5;
/// Lebar wajah (di foto setengah ukuran) di bawah ini dibuat sidiknya dari foto ukuran asli: 56 = 112 piksel asli, ukuran masukan ArcFace.
const LEBAR_PAKAI_PENUH: f32 = 56.0;
const AMBANG_NMS: f32 = 0.4;
const ARCFACE: [[f32; 2]; 5] =
    [[38.2946, 51.6963], [73.5318, 51.5014], [56.0252, 71.7366], [41.5493, 92.3655], [70.7299, 92.2041]];

pub struct Mesin {
    /// satu sesi per ukuran di UKURAN_DET: DirectML butuh ukuran masukan yang tetap
    det: Vec<Session>,
    rec: Session,
    sekaligus: usize,
}

/// Folder berisi onnxruntime.dll: di samping .exe.
pub fn folder_program() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

static ENV: std::sync::OnceLock<ort::environment::Environment> = std::sync::OnceLock::new();

pub fn siapkan_ort() -> Result<(), String> {
    static SIAP: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    SIAP.get_or_init(|| {
        let dir = std::env::var_os("TW_ORT_DIR").map(PathBuf::from).unwrap_or_else(folder_program);
        let env = ort::init_from(dir.join("onnxruntime.dll")).map_err(|e| format!("onnxruntime.dll tidak bisa dimuat: {e}"))?;
        let env = env.with_name("TagWajah").build().map_err(|e| e.to_string())?;
        let _ = ENV.set(env);
        Ok(())
    })
    .clone()
}

/// `ukuran`: kunci dimensi bebas model (tinggi dan lebar "?" di det_10g, jumlah wajah "None" di w600k_r50).
/// `gpu`: pakai kartu grafis lewat DirectML (NVIDIA/AMD/Intel).
pub fn sesi(file: &Path, ukuran: Option<(&str, usize)>, gpu: bool) -> Result<Session, String> {
    let mut b = Session::builder(ENV.get().expect("onnxruntime belum dimuat")).map_err(|e| e.to_string())?;
    if gpu {
        use ort::ep::directml::{DirectML, PerformancePreference};
        b = b
            .with_memory_pattern(false)
            .and_then(|b| b.with_execution_providers([DirectML::default().with_performance_preference(PerformancePreference::HighPerformance).build()]))
            .map_err(|e| e.to_string())?;
    }
    if let Some((nama, s)) = ukuran {
        b = b.with_dimension_override(nama, s as i64).map_err(|e| e.to_string())?;
    }
    b.commit_from_file(file).map_err(|e| e.to_string())
}

impl Mesin {
    /// Kartu grafis dulu; kalau gagal dimuat atau gagal dicoba, pakai prosesor. TW_CPU=1 memaksa prosesor.
    pub fn muat(model: &Path) -> Result<Mesin, String> {
        siapkan_ort()?;
        if std::env::var_os("TW_CPU").is_none()
            && let Ok(m) = Self::buat(model, true).and_then(|mut m| m.coba().map(|_| m))
        {
            return Ok(m);
        }
        Self::buat(model, false)
    }

    fn buat(model: &Path, gpu: bool) -> Result<Mesin, String> {
        let det = UKURAN_DET.iter().map(|&s| sesi(&model.join(FILE_MODEL[0]), Some(("?", s)), gpu)).collect::<Result<_, _>>()?;
        // di prosesor: asli + cermin dalam satu jalan
        let sekaligus = if gpu { SIDIK_SEKALIGUS } else { 2 };
        let rec = sesi(&model.join(FILE_MODEL[1]), Some(("None", sekaligus)), gpu)?;
        Ok(Mesin { det, rec, sekaligus })
    }

    /// Jalankan kedua model sekali pada gambar kosong: memastikan kartu grafisnya benar-benar bisa dipakai.
    fn coba(&mut self) -> Result<(), String> {
        let g = Gambar { w: 200, h: 150, px: vec![128; 200 * 150 * 3] };
        self.deteksi(&g).map_err(|e| e.to_string())?;
        self.sidik(&g, &[[[70.0, 60.0], [130.0, 60.0], [100.0, 80.0], [75.0, 110.0], [125.0, 110.0]]]).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Semua wajah di gambar `g`, urut dari skor tertinggi.
    /// Wajah yang lebih sempit dari `LEBAR_PAKAI_PENUH` dibuat sidiknya dari foto ukuran asli (`penuh()`, dibaca kalau perlu saja):
    /// wajah kecil yang diperbesar dari foto setengah ukuran terlalu buram dan mudah tertukar dengan orang lain.
    pub fn wajah(&mut self, g: &Gambar, penuh: impl FnOnce() -> Option<Gambar>) -> Result<Vec<Wajah>, String> {
        let mut hasil = self.deteksi(g).map_err(|e| e.to_string())?;
        let kecil = |w: &Wajah| w.bbox[2] - w.bbox[0] < LEBAR_PAKAI_PENUH;
        let besar_foto = if hasil.iter().any(kecil) { penuh().filter(|p| p.w > g.w) } else { None };
        let (mut biasa, mut dari_penuh) = (vec![], vec![]);
        for (i, w) in hasil.iter().enumerate() {
            match &besar_foto {
                Some(p) if kecil(w) => {
                    let k = p.w as f32 / g.w as f32;
                    dari_penuh.push((i, w.kps.map(|[x, y]| [x * k, y * k])));
                }
                _ => biasa.push((i, w.kps)),
            }
        }
        let e1 = self.sidik(g, &biasa.iter().map(|x| x.1).collect::<Vec<_>>()).map_err(|e| e.to_string())?;
        for ((i, _), (e, m)) in biasa.iter().zip(e1) {
            hasil[*i].emb = e;
            hasil[*i].mutu = m;
        }
        if let Some(p) = &besar_foto {
            let e2 = self.sidik(p, &dari_penuh.iter().map(|x| x.1).collect::<Vec<_>>()).map_err(|e| e.to_string())?;
            for ((i, _), (e, m)) in dari_penuh.iter().zip(e2) {
                hasil[*i].emb = e;
                hasil[*i].mutu = m;
            }
        }
        for w in &mut hasil {
            w.mutu.titik = w.kps;
        }
        Ok(hasil)
    }

    fn deteksi(&mut self, g: &Gambar) -> ort::Result<Vec<Wajah>> {
        let tepi = (g.w.max(g.h) as f32 * TEPI_DET) as usize;
        let mut besar = Gambar { w: g.w + 2 * tepi, h: g.h + 2 * tepi, px: vec![0u8; (g.w + 2 * tepi) * (g.h + 2 * tepi) * 3] };
        for y in 0..g.h {
            let a = ((y + tepi) * besar.w + tepi) * 3;
            besar.px[a..a + g.w * 3].copy_from_slice(&g.px[y * g.w * 3..(y + 1) * g.w * 3]);
        }
        let mut calon = vec![];
        for (i, s) in UKURAN_DET.into_iter().enumerate() {
            calon.extend(self.deteksi_ukuran(i, &besar, s, tepi as f32)?);
        }
        calon.sort_by(|a, b| b.skor.total_cmp(&a.skor));
        Ok(nms(calon))
    }

    /// Wajah pada satu ukuran masukan; koordinat dikembalikan ke gambar tanpa tepi.
    fn deteksi_ukuran(&mut self, i: usize, g: &Gambar, s: usize, tepi: f32) -> ort::Result<Vec<Wajah>> {
        let (nw, nh) = if g.h as f32 / g.w as f32 > 1.0 {
            (((s as f32) / (g.h as f32 / g.w as f32)) as usize, s)
        } else {
            (s, ((s as f32) * (g.h as f32 / g.w as f32)) as usize)
        };
        let (nw, nh) = (nw.max(1), nh.max(1));
        let skala = nh as f32 / g.h as f32;
        let kecil = ubah_ukuran(g, nw, nh);
        let mut data = vec![(0.0 - 127.5) / 128.0; 3 * s * s];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..3 {
                    data[c * s * s + y * s + x] = (kecil.px[(y * nw + x) * 3 + c] as f32 - 127.5) / 128.0;
                }
            }
        }
        let masuk = Tensor::from_array(([1usize, 3, s, s], data))?;
        let keluar = self.det[i].run(ort::inputs![masuk])?;
        let mut calon: Vec<Wajah> = vec![];
        for (k, langkah) in [8usize, 16, 32].into_iter().enumerate() {
            let (_, skor) = keluar[k].try_extract_tensor::<f32>()?;
            let (_, kotak) = keluar[k + 3].try_extract_tensor::<f32>()?;
            let (_, titik) = keluar[k + 6].try_extract_tensor::<f32>()?;
            let lebar = s / langkah;
            for (i, &sk) in skor.iter().enumerate() {
                if sk < AMBANG_DET {
                    continue;
                }
                let pos = i / 2; // 2 anchor per titik
                let (cx, cy) = (((pos % lebar) * langkah) as f32, ((pos / lebar) * langkah) as f32);
                let d = |j: usize| kotak[i * 4 + j] * langkah as f32;
                let bbox = [(cx - d(0)) / skala - tepi, (cy - d(1)) / skala - tepi, (cx + d(2)) / skala - tepi, (cy + d(3)) / skala - tepi];
                let mut kps = [[0f32; 2]; 5];
                for (j, p) in kps.iter_mut().enumerate() {
                    *p = [
                        (cx + titik[i * 10 + j * 2] * langkah as f32) / skala - tepi,
                        (cy + titik[i * 10 + j * 2 + 1] * langkah as f32) / skala - tepi,
                    ];
                }
                calon.push(Wajah { bbox, skor: sk, kps, emb: vec![], mutu: Default::default() });
            }
        }
        Ok(calon)
    }

    /// Sidik semua wajah, beberapa sekaligus dalam satu kali jalan (jauh lebih cepat di kartu grafis).
    /// Tiap wajah dibaca dua kali, asli dan dicerminkan, lalu dijumlah: sidiknya lebih stabil (cara uji insightface).
    fn sidik(&mut self, g: &Gambar, kps: &[[[f32; 2]; 5]]) -> ort::Result<Vec<(Vec<f32>, crate::data::Mutu)>> {
        if kps.is_empty() {
            return Ok(vec![]);
        }
        const SISI: usize = 112 * 112;
        let mut hasil = Vec::with_capacity(kps.len());
        let n = self.sekaligus; // genap: pasangan asli + cermin
        for bagian in kps.chunks(n / 2) {
            // jumlah tetap (sisanya nol): DirectML gagal kalau ukuran masukan berubah-ubah
            let mut data = vec![0f32; n * 3 * SISI];
            let mut tajam = vec![];
            for (k, titik) in bagian.iter().enumerate() {
                let wajah = ratakan(g, titik);
                tajam.push(ketajaman(&wajah));
                for cermin in [false, true] {
                    let d = &mut data[(2 * k + cermin as usize) * 3 * SISI..];
                    for y in 0..112 {
                        for x in 0..112 {
                            let sx = if cermin { 111 - x } else { x };
                            for c in 0..3 {
                                d[c * SISI + y * 112 + x] = (wajah[(y * 112 + sx) * 3 + c] - 127.5) / 127.5;
                            }
                        }
                    }
                }
            }
            let masuk = Tensor::from_array(([n, 3, 112, 112], data))?;
            let keluar = self.rec.run(ort::inputs![masuk])?;
            let (_, emb) = keluar[0].try_extract_tensor::<f32>()?;
            let d = emb.len() / n;
            hasil.extend((0..bagian.len()).map(|k| {
                let e: Vec<f32> = (0..d).map(|j| emb[2 * k * d + j] + emb[(2 * k + 1) * d + j]).collect();
                let m = e.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
                (e.iter().map(|v| v / m).collect::<Vec<f32>>(), crate::data::Mutu { tajam: tajam[k], norma: m, ..Default::default() })
            }));
        }
        Ok(hasil)
    }
}

fn nms(calon: Vec<Wajah>) -> Vec<Wajah> {
    let luas = |b: &[f32; 4]| (b[2] - b[0] + 1.0) * (b[3] - b[1] + 1.0);
    let mut simpan: Vec<Wajah> = vec![];
    for w in calon {
        let tumpang = simpan.iter().any(|s| {
            let (a, b) = (&s.bbox, &w.bbox);
            let iw = (a[2].min(b[2]) - a[0].max(b[0]) + 1.0).max(0.0);
            let ih = (a[3].min(b[3]) - a[1].max(b[1]) + 1.0).max(0.0);
            let irisan = iw * ih;
            irisan / (luas(a) + luas(b) - irisan) > AMBANG_NMS
        });
        if !tumpang {
            simpan.push(w);
        }
    }
    simpan
}

/// Ragam Laplacian (warna abu-abu) dari wajah 112x112, hanya bagian tengah supaya latar tidak ikut.
fn ketajaman(w: &[f32]) -> f32 {
    let abu = |x: usize, y: usize| w[(y * 112 + x) * 3..][..3].iter().sum::<f32>() / 3.0;
    let (mut n, mut j, mut j2) = (0f32, 0f32, 0f32);
    for y in 30..100 {
        for x in 26..86 {
            let l = abu(x - 1, y) + abu(x + 1, y) + abu(x, y - 1) + abu(x, y + 1) - 4.0 * abu(x, y);
            n += 1.0;
            j += l;
            j2 += l * l;
        }
    }
    j2 / n - (j / n) * (j / n)
}

/// Wajah 112x112 yang diluruskan ke posisi standar ArcFace (5 titik: mata, hidung, mulut).
fn ratakan(g: &Gambar, kps: &[[f32; 2]; 5]) -> Vec<f32> {
    // transformasi kemiripan (skala + putar + geser) kuadrat terkecil dari titik wajah ke posisi standar
    let rata = |v: &[[f32; 2]; 5]| {
        let (sx, sy) = v.iter().fold((0.0, 0.0), |(a, b), p| (a + p[0], b + p[1]));
        (sx / 5.0, sy / 5.0)
    };
    let ((mx, my), (dx, dy)) = (rata(kps), rata(&ARCFACE));
    let (mut atas_a, mut atas_b, mut bawah) = (0f32, 0f32, 0f32);
    for (s, d) in kps.iter().zip(ARCFACE.iter()) {
        let (sx, sy, tx, ty) = (s[0] - mx, s[1] - my, d[0] - dx, d[1] - dy);
        atas_a += sx * tx + sy * ty;
        atas_b += sx * ty - sy * tx;
        bawah += sx * sx + sy * sy;
    }
    let (a, b) = (atas_a / bawah, atas_b / bawah);
    let (tx, ty) = (dx - (a * mx - b * my), dy - (b * mx + a * my));
    // tiap piksel hasil diambil dari gambar asli lewat kebalikan transformasinya
    let det = a * a + b * b;
    let mut out = vec![0f32; 112 * 112 * 3];
    for y in 0..112 {
        for x in 0..112 {
            let (u, v) = (x as f32 - tx, y as f32 - ty);
            let (sx, sy) = ((a * u + b * v) / det, (-b * u + a * v) / det);
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            for c in 0..3 {
                let p = |xx: f32, yy: f32| {
                    if xx < 0.0 || yy < 0.0 || xx >= g.w as f32 || yy >= g.h as f32 {
                        0.0
                    } else {
                        g.ambil(xx as usize, yy as usize, c)
                    }
                };
                let nilai = (p(x0, y0) * (1.0 - fx) + p(x0 + 1.0, y0) * fx) * (1.0 - fy)
                    + (p(x0, y0 + 1.0) * (1.0 - fx) + p(x0 + 1.0, y0 + 1.0) * fx) * fy;
                out[(y * 112 + x) * 3 + c] = nilai.round();
            }
        }
    }
    out
}
