//! Model wajah insightface buffalo_l dan pendeteksi orang YOLOX-S: diunduh sekali saat pertama dipakai.

use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;

use crate::wajah::{FILE_MODEL, FILE_ORANG};

const URL_MODEL: &str = "https://github.com/deepinsight/insightface/releases/download/model-zoo/buffalo_l.zip";
const URL_ORANG: &str = "https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_s.onnx";

/// Lokasi yang sama dengan insightface, jadi model yang sudah ada tidak diunduh lagi.
pub fn folder_model() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".insightface").join("models").join("buffalo_l")
}

pub fn model_orang() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("TagWajah").join("model").join(FILE_ORANG)
}

fn ada_wajah() -> bool {
    FILE_MODEL.iter().all(|f| folder_model().join(f).exists())
}

pub fn ada() -> bool {
    ada_wajah() && model_orang().exists()
}

/// Unduh model yang belum ada. Unduhan ditulis ke file .part dulu, supaya unduhan yang putus tidak meninggalkan model rusak.
pub fn unduh(lapor: &dyn Fn(u64, u64)) -> Result<(), String> {
    if !ada_wajah() {
        unduh_wajah(lapor)?;
    }
    let orang = model_orang();
    if !orang.exists() {
        fs::create_dir_all(orang.parent().unwrap()).map_err(|e| e.to_string())?;
        let part = orang.with_extension("part");
        ambil(URL_ORANG, &part, lapor)?;
        fs::rename(&part, &orang).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn ambil(url: &str, part: &std::path::Path, lapor: &dyn Fn(u64, u64)) -> Result<(), String> {
    let mut r = ureq::get(url).header("User-Agent", "TagWajah").call().map_err(|e| e.to_string())?;
    let total = r.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(0);
    let mut baca = r.body_mut().as_reader();
    let mut f = fs::File::create(part).map_err(|e| e.to_string())?;
    let (mut sudah, mut buf) = (0u64, vec![0u8; 1 << 16]);
    loop {
        let n = baca.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        sudah += n as u64;
        lapor(sudah, total);
    }
    f.flush().map_err(|e| e.to_string())
}

/// Unduh lalu ekstrak ke folder sementara dulu.
fn unduh_wajah(lapor: &dyn Fn(u64, u64)) -> Result<(), String> {
    let model = folder_model();
    let induk = model.parent().unwrap();
    fs::create_dir_all(induk).map_err(|e| e.to_string())?;
    let part = induk.join("buffalo_l.zip.part");
    ambil(URL_MODEL, &part, lapor)?;
    let baru = induk.join("buffalo_l.baru");
    let _ = fs::remove_dir_all(&baru);
    let mut z = zip::ZipArchive::new(fs::File::open(&part).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    z.extract(&baru).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&model);
    fs::rename(&baru, &model).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&part);
    Ok(())
}
