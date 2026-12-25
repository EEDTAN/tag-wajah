//! Data aplikasi di %LOCALAPPDATA%\TagWajah: nama orang, koreksi, tag yang pernah ditulis, dan cache wajah.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub fn folder_data() -> PathBuf {
    let d = std::env::var_os("TW_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("TagWajah"));
    let _ = fs::create_dir_all(&d);
    d
}

pub fn tulis_aman(file: &Path, isi: &[u8]) -> std::io::Result<()> {
    let tmp = file.with_extension("tmp");
    fs::write(&tmp, isi)?;
    fs::rename(tmp, file)
}

/// Kunci satu wajah: jalur foto + urutan wajah di foto itu.
pub fn kunci_wajah(foto: &Path, i: usize) -> String {
    format!("{}|{i}", foto.to_string_lossy())
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Simpanan {
    /// folder foto terakhir
    pub folder: Option<PathBuf>,
    /// contoh wajah (rata-rata kelompok, sudah dinormalkan) per nama, untuk mengenali lagi saat dipindai ulang
    pub contoh: HashMap<String, Vec<Vec<f32>>>,
    /// koreksi per wajah: Some(nama) = wajah ini orang itu, None = bukan siapa-siapa
    pub koreksi: HashMap<String, Option<String>>,
    /// nama yang terakhir ditulis aplikasi ke tag tiap foto (supaya bisa diganti tanpa menghapus tag lain)
    pub ditulis: HashMap<String, Vec<String>>,
    /// nama wajah yang sudah tertulis ke tag: tidak berubah lagi walaupun cara menebaknya berubah
    pub terkunci: HashMap<String, String>,
    /// nama yang ditambahkan sendiri ke foto (orang yang tidak terdeteksi sama sekali)
    pub manual: HashMap<String, Vec<String>>,
    /// tampilan kartu orang: persegi panjang ke bawah (bukan kotak)
    pub kartu_tinggi: bool,
    /// ukuran kartu orang: 0 besar, 1 sedang, 2 kecil
    pub kartu_ukuran: u8,
}

impl Simpanan {
    pub fn muat() -> Simpanan {
        fs::read_to_string(folder_data().join("data.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn simpan(&self) {
        if let Ok(s) = serde_json::to_string(self) {
            let _ = tulis_aman(&folder_data().join("data.json"), s.as_bytes());
        }
    }
}

// ---------------- cache pindaian ----------------

#[derive(Clone, Serialize, Deserialize)]
pub struct WajahSimpan {
    pub bbox: [f32; 4],
    pub skor: f32,
    pub emb: Vec<half::f16>,
    /// nilai "bukan orang sungguhan" (patung.rs); None = belum diperiksa
    pub benda: Option<f32>,
    /// None = dari versi lama, fotonya perlu dibaca ulang
    pub mutu: Option<Mutu>,
}

/// Bahan untuk menilai kejelasan wajah.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Mutu {
    /// mata kiri, mata kanan, hidung, ujung mulut kiri dan kanan
    pub titik: [[f32; 2]; 5],
    /// ragam Laplacian wajah 112x112 yang sudah diluruskan: kecil = buram
    pub tajam: f32,
    /// panjang vektor sidik sebelum dinormalkan: wajah yang sulit dikenali vektornya pendek
    pub norma: f32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Rekaman {
    /// (ukuran, waktu ubah): kalau berubah, foto dibaca ulang
    pub sig: (u64, i64),
    pub gagal: bool,
    pub wajah: Vec<WajahSimpan>,
}

pub type Cache = HashMap<String, Rekaman>;

const FILE_CACHE: &str = "cache5.bin";
/// v4 (1.2.14): sama, tanpa `mutu`. Fotonya dibaca ulang, tapi hasil pemeriksaan patungnya dipakai lagi.
const FILE_CACHE4: &str = "cache4.bin";

pub fn muat_cache() -> Cache {
    let dir = folder_data();
    for lama in ["cache.bin", "cache2.bin", "cache3.bin"] {
        let _ = fs::remove_file(dir.join(lama));
    }
    if let Some(c) = fs::read(dir.join(FILE_CACHE)).ok().and_then(|b| bincode::deserialize(&b).ok()) {
        let _ = fs::remove_file(dir.join(FILE_CACHE4));
        return c;
    }
    type Wajah4 = ([f32; 4], f32, Vec<half::f16>, Option<f32>);
    type Rekaman4 = ((u64, i64), bool, Vec<Wajah4>);
    let lama: HashMap<String, Rekaman4> = fs::read(dir.join(FILE_CACHE4)).ok().and_then(|b| bincode::deserialize(&b).ok()).unwrap_or_default();
    lama.into_iter()
        .map(|(k, (sig, gagal, w))| {
            let wajah = w.into_iter().map(|(bbox, skor, emb, benda)| WajahSimpan { bbox, skor, emb, benda, mutu: None }).collect();
            (k, Rekaman { sig, gagal, wajah })
        })
        .collect()
}

pub fn simpan_cache(c: &Cache) -> std::io::Result<()> {
    tulis_aman(&folder_data().join(FILE_CACHE), &bincode::serialize(c).map_err(std::io::Error::other)?)
}

pub fn sig(p: &Path) -> Option<(u64, i64)> {
    let m = fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((m.len(), t))
}
