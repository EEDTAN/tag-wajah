//! Membaca dan menulis kolom "Tags" foto lewat sistem properti Windows,
//! jadi hasilnya sama persis dengan mengetik tag di Properties → Details.

use std::path::Path;

use windows::Win32::Storage::EnhancedStorage::PKEY_Keywords;
use windows::Win32::System::Com::StructuredStorage::{InitPropVariantFromStringVector, PropVariantClear, PropVariantToStringVectorAlloc};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Shell::PropertiesSystem::{GPS_DEFAULT, GPS_READWRITE, IPropertyStore, SHGetPropertyStoreFromParsingName};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// Wajib dipanggil sekali di tiap thread sebelum `baca`/`tulis`.
pub fn siapkan_thread() {
    // SAFETY: inisialisasi COM biasa; dipanggil berulang di thread yang sama tidak masalah
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

fn toko(file: &Path, tulis: bool) -> windows::core::Result<IPropertyStore> {
    let jalur = HSTRING::from(file.as_os_str());
    // SAFETY: jalur hidup selama pemanggilan
    unsafe { SHGetPropertyStoreFromParsingName(&jalur, None, if tulis { GPS_READWRITE } else { GPS_DEFAULT }) }
}

fn ambil(t: &IPropertyStore) -> windows::core::Result<Vec<String>> {
    // SAFETY: PROPVARIANT dibersihkan, larik string dibebaskan dengan CoTaskMemFree
    unsafe {
        let mut v = t.GetValue(&PKEY_Keywords)?;
        let mut larik: *mut PWSTR = std::ptr::null_mut();
        let mut n = 0u32;
        let hasil = PropVariantToStringVectorAlloc(&v, &mut larik, &mut n);
        let _ = PropVariantClear(&mut v);
        if hasil.is_err() {
            return Ok(vec![]); // kolom kosong
        }
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n as usize {
            let s = *larik.add(i);
            out.push(s.to_string().unwrap_or_default());
            CoTaskMemFree(Some(s.0 as _));
        }
        CoTaskMemFree(Some(larik as _));
        Ok(out)
    }
}

/// Tag yang sekarang tertulis di foto.
pub fn baca(file: &Path) -> Result<Vec<String>, String> {
    ambil(&toko(file, false).map_err(|e| e.message())?).map_err(|e| e.message())
}

/// Ganti isi kolom Tags dengan `tag`.
pub fn tulis(file: &Path, tag: &[String]) -> Result<(), String> {
    let t = toko(file, true).map_err(|e| e.message())?;
    let lebar: Vec<HSTRING> = tag.iter().map(HSTRING::from).collect();
    let ptr: Vec<PCWSTR> = lebar.iter().map(|h| PCWSTR(h.as_ptr())).collect();
    // SAFETY: string hidup selama pemanggilan; PROPVARIANT dibersihkan sesudahnya
    unsafe {
        let mut v = InitPropVariantFromStringVector(Some(&ptr)).map_err(|e| e.message())?;
        let r = t.SetValue(&PKEY_Keywords, &v).and_then(|_| t.Commit());
        let _ = PropVariantClear(&mut v);
        r.map_err(|e| e.message())
    }
}

/// Tag baru: tag lama yang bukan tulisan aplikasi tetap ada, nama lama dari aplikasi diganti nama sekarang.
pub fn gabung(sekarang: &[String], dulu_dari_app: &[String], nama: &[String]) -> Vec<String> {
    let mut out: Vec<String> = sekarang.iter().filter(|t| !dulu_dari_app.iter().any(|d| d.eq_ignore_ascii_case(t))).cloned().collect();
    for n in nama {
        if !out.iter().any(|t| t.eq_ignore_ascii_case(n)) {
            out.push(n.clone());
        }
    }
    out
}

#[cfg(test)]
mod tes {
    use super::*;

    #[test]
    fn gabung_tag() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        // tag buatan pengguna "Liburan" tetap; "Budi" (dulu dari aplikasi) diganti "Sari"
        assert_eq!(gabung(&s(&["Liburan", "Budi"]), &s(&["Budi"]), &s(&["Sari"])), s(&["Liburan", "Sari"]));
        // tidak dobel walau beda huruf besar-kecil
        assert_eq!(gabung(&s(&["mama"]), &[], &s(&["Mama", "Bapak"])), s(&["mama", "Bapak"]));
        assert_eq!(gabung(&s(&["Budi"]), &s(&["Budi"]), &[]), Vec::<String>::new());
    }

    /// Tulis lalu baca lagi di salinan foto JPG sungguhan (dibuat di folder sementara).
    #[test]
    fn tulis_lalu_baca() {
        siapkan_thread();
        let dir = std::env::temp_dir().join(format!("tw-tes-tag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("coba.jpg");
        image::RgbImage::from_pixel(64, 48, image::Rgb([200, 120, 90])).save(&f).unwrap();
        assert_eq!(baca(&f).unwrap(), Vec::<String>::new());
        let tag = vec!["Mama".to_string(), "Bapak Ali".to_string()];
        tulis(&f, &tag).unwrap();
        assert_eq!(baca(&f).unwrap(), tag);
        tulis(&f, &[]).unwrap();
        assert_eq!(baca(&f).unwrap(), Vec::<String>::new());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
