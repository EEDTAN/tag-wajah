//! Orang sungguhan atau bukan? Potongan wajah dibandingkan dengan kalimat "patung", "boneka", "kartun", dst. memakai
//! CLIP ViT-B/32. Vektor kalimatnya ada di patung.bin (dibuat oleh buat_patung.py).

use image::{RgbImage, imageops};
use ort::session::Session;
use ort::value::Tensor;

use crate::pindai::titik;
use crate::wajah::Gambar;

const URL: &str = "https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/main/onnx/vision_model_q4.onnx";
const UKURAN_FILE: u64 = 63_642_858;
const SISI: usize = 224;
const DIM: usize = 512;
/// Banyak potongan dalam satu kali jalan.
const SEKALIGUS: usize = 16;
/// Nilai di atas ini = bukan orang sungguhan. Diukur: patung Merlion 7,9 ke atas, orang di foto yang sama paling tinggi 3,0;
/// dari 979 wajah lain 3 salah ditandai.
pub const AMBANG_PATUNG: f32 = 4.5;

/// Di atas ini pasti patung: namanya dilepas walaupun kartunya sudah bernama.
pub const AMBANG_PASTI: f32 = 7.5;

pub struct Pemeriksa(Session);

impl Pemeriksa {
    /// Model diunduh sekali (64 MB) ke folder data. TW_PATUNG = lokasi model yang sudah ada.
    pub fn muat(lapor: &dyn Fn(u64, u64)) -> Result<Pemeriksa, String> {
        crate::wajah::siapkan_ort()?;
        let file = std::env::var_os("TW_PATUNG").map(Into::into).unwrap_or_else(|| crate::data::folder_data().join("clip.onnx"));
        if !file.exists() {
            let part = file.with_extension("part");
            crate::model::ambil(URL, &part, lapor)?;
            if std::fs::metadata(&part).map_err(|e| e.to_string())?.len() != UKURAN_FILE {
                return Err("unduhan model tidak lengkap".into());
            }
            std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
        }
        crate::wajah::sesi(&file, None, false).map(Pemeriksa)
    }

    /// Nilai "bukan orang" untuk tiap potongan dari `potongan`.
    pub fn nilai(&mut self, g: &[RgbImage]) -> Result<Vec<f32>, String> {
        const RATA: [f32; 3] = [0.48145466, 0.4578275, 0.40821073];
        const SIMPANG: [f32; 3] = [0.26862954, 0.261_302_6, 0.275_777_1];
        let mut hasil = vec![];
        for g in g.chunks(SEKALIGUS) {
            let n = SISI * SISI;
            let mut data = vec![0f32; g.len() * 3 * n];
            for (k, g) in g.iter().enumerate() {
                for (i, p) in g.pixels().enumerate() {
                    for c in 0..3 {
                        data[(k * 3 + c) * n + i] = (p[c] as f32 / 255.0 - RATA[c]) / SIMPANG[c];
                    }
                }
            }
            let masuk = Tensor::from_array(([g.len(), 3, SISI, SISI], data)).map_err(|e| e.to_string())?;
            let keluar = self.0.run(ort::inputs![masuk]).map_err(|e| e.to_string())?;
            let (_, e) = keluar["image_embeds"].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
            hasil.extend(e.chunks(DIM).map(nilai_vektor));
        }
        Ok(hasil)
    }
}

/// Seberapa jauh wajah ini lebih mirip salah satu kalimat benda daripada wajah pada umumnya (dalam simpangan baku).
fn nilai_vektor(v: &[f32]) -> f32 {
    static KATA: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    let kata = KATA.get_or_init(|| include_bytes!("patung.bin").chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect());
    let (orang, benda) = kata.split_at(DIM);
    let p = titik(v, v).sqrt().max(1e-9);
    let o = titik(v, orang) / p;
    benda.chunks_exact(DIM + 2).map(|b| (titik(v, &b[..DIM]) / p - o - b[DIM]) / b[DIM + 1]).fold(f32::MIN, f32::max)
}

/// Wajah dan sekitarnya (setengah lebar wajah di tiap sisi), 224x224; bagian di luar foto hitam.
pub fn potongan(g: &Gambar, b: &[f32; 4]) -> RgbImage {
    let t = (b[2] - b[0]) * 0.5;
    let (x0, y0, x1, y1) = ((b[0] - t) as i64, (b[1] - t) as i64, (b[2] + t) as i64, (b[3] + t) as i64);
    let p = RgbImage::from_fn((x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32, |x, y| {
        let (x, y) = (x0 + x as i64, y0 + y as i64);
        if x < 0 || y < 0 || x >= g.w as i64 || y >= g.h as i64 {
            return image::Rgb([0; 3]);
        }
        let i = (y as usize * g.w + x as usize) * 3;
        image::Rgb([g.px[i], g.px[i + 1], g.px[i + 2]])
    });
    imageops::resize(&p, SISI as u32, SISI as u32, imageops::FilterType::Triangle)
}
