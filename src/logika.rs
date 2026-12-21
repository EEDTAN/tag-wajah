//! Siapa ada di foto mana: gabungan hasil pindai, nama kelompok, dan koreksi pengguna. Tanpa tampilan, supaya mudah dites.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::data::{Simpanan, kunci_wajah};
use crate::pindai::{Hasil, kenali};

pub struct Album {
    pub hasil: Hasil,
    pub simpan: Simpanan,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Siapa {
    Nama(String),
    /// kelompok wajah yang belum diberi nama
    Kelompok(usize),
}

pub struct Orang {
    pub siapa: Siapa,
    /// indeks foto, urut
    pub foto: Vec<usize>,
    /// wajah contoh untuk kartu (yang paling besar); indeks wajah `TANPA_WAJAH` = nama tambahan, pakai seluruh foto
    pub wajah: (usize, usize),
}

/// Penanda "tidak ada kotak wajah": nama ditambahkan sendiri ke seluruh foto.
pub const TANPA_WAJAH: usize = usize::MAX;

/// Nama yang aman dipakai sebagai tag: spasi dirapikan, titik koma (pemisah tag di Windows) jadi koma.
pub fn rapikan_nama(n: &str) -> Option<String> {
    let n = n.replace(';', ",").split_whitespace().collect::<Vec<_>>().join(" ");
    (!n.is_empty()).then_some(n)
}

impl Album {
    pub fn nama_wajah(&self, fi: usize, wi: usize) -> Option<String> {
        if let Some(k) = self.simpan.koreksi.get(&kunci_wajah(&self.hasil.foto[fi].path, wi)) {
            return k.clone();
        }
        self.hasil.foto[fi].wajah[wi].kel.and_then(|k| self.hasil.kelompok[k].nama.clone())
    }

    /// Nama yang ditambahkan sendiri ke satu foto.
    pub fn nama_manual(&self, fi: usize) -> &[String] {
        self.simpan.manual.get(&self.hasil.foto[fi].path.to_string_lossy().to_string()).map_or(&[], |v| v.as_slice())
    }

    /// Tambah nama ke seluruh foto, atau hapus kalau sudah ada.
    pub fn ubah_manual(&mut self, fi: usize, nama: &str) {
        let Some(nama) = rapikan_nama(nama) else { return };
        let daftar = self.simpan.manual.entry(self.hasil.foto[fi].path.to_string_lossy().to_string()).or_default();
        match daftar.iter().position(|n| *n == nama) {
            Some(i) => {
                daftar.remove(i);
            }
            None => daftar.push(nama),
        }
        self.simpan.manual.retain(|_, v| !v.is_empty());
    }

    /// Nama semua orang di satu foto (dari wajah dan tambahan sendiri), urut abjad, tanpa dobel.
    pub fn nama_foto(&self, fi: usize) -> Vec<String> {
        let mut s: BTreeSet<String> = (0..self.hasil.foto[fi].wajah.len()).filter_map(|wi| self.nama_wajah(fi, wi)).collect();
        s.extend(self.nama_manual(fi).iter().cloned());
        s.into_iter().collect()
    }

    /// Foto yang belum punya nama sama sekali.
    pub fn foto_tanpa_nama(&self) -> Vec<usize> {
        (0..self.hasil.foto.len()).filter(|&fi| self.nama_foto(fi).is_empty()).collect()
    }

    fn luas(&self, (fi, wi): (usize, usize)) -> f32 {
        if wi == TANPA_WAJAH {
            return 0.0;
        }
        let b = self.hasil.foto[fi].wajah[wi].bbox;
        (b[2] - b[0]) * (b[3] - b[1])
    }

    /// Semua orang: yang bernama digabung per nama, lalu kelompok tanpa nama yang punya minimal `min_wajah` wajah.
    pub fn orang(&self, min_wajah: usize) -> Vec<Orang> {
        let mut bernama: BTreeMap<String, (BTreeSet<usize>, (usize, usize))> = BTreeMap::new();
        let mut tanpa: BTreeMap<usize, (BTreeSet<usize>, (usize, usize), usize)> = BTreeMap::new();
        for (fi, f) in self.hasil.foto.iter().enumerate() {
            for wi in 0..f.wajah.len() {
                let w = (fi, wi);
                match self.nama_wajah(fi, wi) {
                    Some(n) => {
                        let e = bernama.entry(n).or_insert_with(|| (BTreeSet::new(), w));
                        e.0.insert(fi);
                        if self.luas(w) > self.luas(e.1) {
                            e.1 = w;
                        }
                    }
                    None => {
                        let kor = self.simpan.koreksi.contains_key(&kunci_wajah(&f.path, wi));
                        if let (Some(k), false) = (f.wajah[wi].kel, kor) {
                            let e = tanpa.entry(k).or_insert_with(|| (BTreeSet::new(), w, 0));
                            e.0.insert(fi);
                            e.2 += 1;
                            if self.luas(w) > self.luas(e.1) {
                                e.1 = w;
                            }
                        }
                    }
                }
            }
        }
        for fi in 0..self.hasil.foto.len() {
            for n in self.nama_manual(fi) {
                bernama.entry(n.clone()).or_insert_with(|| (BTreeSet::new(), (fi, TANPA_WAJAH))).0.insert(fi);
            }
        }
        let mut out: Vec<Orang> = bernama.into_iter().map(|(n, (f, w))| Orang { siapa: Siapa::Nama(n), foto: f.into_iter().collect(), wajah: w }).collect();
        out.sort_by_key(|o| std::cmp::Reverse(o.foto.len()));
        let mut t: Vec<Orang> = tanpa
            .into_iter()
            .filter(|(_, (_, _, n))| *n >= min_wajah)
            .map(|(k, (f, w, _))| Orang { siapa: Siapa::Kelompok(k), foto: f.into_iter().collect(), wajah: w })
            .collect();
        t.sort_by_key(|o| std::cmp::Reverse(o.foto.len()));
        out.extend(t);
        out
    }

    /// Nama-nama yang dikenal, urut abjad.
    pub fn semua_nama(&self) -> Vec<String> {
        let mut s: BTreeSet<String> = self.hasil.kelompok.iter().filter_map(|k| k.nama.clone()).collect();
        s.extend(self.simpan.koreksi.values().flatten().cloned());
        s.extend(self.simpan.manual.values().flatten().cloned());
        s.into_iter().collect()
    }

    /// Isi nama kelompok dari wajah yang pernah diberi nama (dipanggil setelah memindai).
    pub fn kenali_semua(&mut self) {
        for k in &mut self.hasil.kelompok {
            k.nama = kenali(&k.cent, &self.simpan.contoh);
        }
    }

    pub fn beri_nama_kelompok(&mut self, k: usize, nama: &str) {
        let Some(nama) = rapikan_nama(nama) else { return };
        let kel = &mut self.hasil.kelompok[k];
        kel.nama = Some(nama.clone());
        if !kel.cent.is_empty() {
            self.simpan.contoh.entry(nama).or_default().push(kel.cent.clone());
        }
    }

    /// Ganti nama orang di semua tempat. `baru` None = hapus nama (wajahnya jadi belum bernama lagi).
    /// Kalau `baru` sudah dipakai orang lain, keduanya jadi satu orang.
    pub fn ganti_nama(&mut self, lama: &str, baru: Option<&str>) {
        let baru = baru.and_then(rapikan_nama);
        if baru.as_deref() == Some(lama) {
            return;
        }
        for k in &mut self.hasil.kelompok {
            if k.nama.as_deref() == Some(lama) {
                k.nama = baru.clone();
            }
        }
        self.simpan.koreksi.retain(|_, v| v.as_deref() != Some(lama) || baru.is_some());
        for v in self.simpan.koreksi.values_mut() {
            if v.as_deref() == Some(lama) {
                *v = baru.clone();
            }
        }
        for v in self.simpan.manual.values_mut() {
            if let Some(i) = v.iter().position(|n| n == lama) {
                v.remove(i);
                if let Some(b) = &baru
                    && !v.contains(b)
                {
                    v.push(b.clone());
                }
            }
        }
        self.simpan.manual.retain(|_, v| !v.is_empty());
        if let Some(c) = self.simpan.contoh.remove(lama)
            && let Some(b) = &baru
        {
            self.simpan.contoh.entry(b.clone()).or_default().extend(c);
        }
    }

    /// Nama diketik di satu wajah di dalam foto. Kalau wajah itu masih di kartu "Siapa ini?", seluruh kartunya ikut bernama.
    /// Kalau kartunya sudah bernama, wajahnya pernah dibetulkan, atau kartunya campur aduk: hanya wajah itu yang dibetulkan.
    pub fn beri_nama_wajah(&mut self, fi: usize, wi: usize, nama: &str) {
        let f = &self.hasil.foto[fi];
        let belum = !self.simpan.koreksi.contains_key(&kunci_wajah(&f.path, wi));
        match f.wajah[wi].kel {
            Some(k) if belum && self.hasil.kelompok[k].nama.is_none() && !self.hasil.kelompok[k].campur => self.beri_nama_kelompok(k, nama),
            _ => self.koreksi(fi, wi, Some(nama)),
        }
    }

    /// Koreksi satu wajah: Some(nama) = orang itu, None = bukan siapa-siapa.
    pub fn koreksi(&mut self, fi: usize, wi: usize, nama: Option<&str>) {
        let nama = nama.and_then(rapikan_nama);
        self.simpan.koreksi.insert(kunci_wajah(&self.hasil.foto[fi].path, wi), nama);
    }

    /// Keluarkan foto dari satu orang: semua wajah orang itu di foto tersebut jadi "bukan siapa-siapa".
    pub fn keluarkan(&mut self, siapa: &Siapa, fi: usize) {
        if let Siapa::Nama(n) = siapa
            && self.nama_manual(fi).contains(n)
        {
            self.ubah_manual(fi, n);
        }
        for wi in 0..self.hasil.foto[fi].wajah.len() {
            let cocok = match siapa {
                Siapa::Nama(n) => self.nama_wajah(fi, wi).as_deref() == Some(n),
                Siapa::Kelompok(k) => self.hasil.foto[fi].wajah[wi].kel == Some(*k) && self.nama_wajah(fi, wi).is_none(),
            };
            if cocok {
                self.koreksi(fi, wi, None);
            }
        }
    }

    /// Foto yang tag-nya perlu diurus: punya nama sekarang, atau dulu pernah ditulisi nama oleh aplikasi.
    pub fn rencana_tag(&self) -> Vec<(PathBuf, Vec<String>, Vec<String>)> {
        self.hasil
            .foto
            .iter()
            .enumerate()
            .filter(|(_, f)| crate::pindai::bisa_ditag(&f.path))
            .filter_map(|(fi, f)| {
                let nama = self.nama_foto(fi);
                let dulu = self.simpan.ditulis.get(&f.path.to_string_lossy().to_string()).cloned().unwrap_or_default();
                (!(nama.is_empty() && dulu.is_empty()) && nama != dulu).then(|| (f.path.clone(), nama, dulu))
            })
            .collect()
    }

    /// Foto bernama yang formatnya tidak punya kolom Tags (WebP, BMP, GIF).
    pub fn tanpa_kolom_tag(&self) -> usize {
        (0..self.hasil.foto.len()).filter(|&fi| !crate::pindai::bisa_ditag(&self.hasil.foto[fi].path) && !self.nama_foto(fi).is_empty()).count()
    }

    /// Jumlah foto yang punya minimal satu nama.
    pub fn foto_bernama(&self) -> usize {
        (0..self.hasil.foto.len()).filter(|&fi| !self.nama_foto(fi).is_empty()).count()
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::pindai::{Foto, Kelompok, WajahFoto};

    fn album() -> Album {
        let w = |kel| WajahFoto { bbox: [0.0, 0.0, 50.0, 50.0], kel };
        let foto = vec![
            Foto { path: "a.jpg".into(), wajah: vec![w(Some(0)), w(Some(1))] },
            Foto { path: "b.jpg".into(), wajah: vec![w(Some(0))] },
            Foto { path: "c.jpg".into(), wajah: vec![w(Some(1)), w(None)] },
            Foto { path: "d.jpg".into(), wajah: vec![] },
        ];
        let kel = |c: f32, anggota| Kelompok { cent: vec![c, 1.0 - c], anggota, nama: None, campur: false };
        Album {
            hasil: Hasil { foto, kelompok: vec![kel(1.0, vec![(0, 0), (1, 0)]), kel(0.0, vec![(0, 1), (2, 0)])] },
            simpan: Simpanan::default(),
        }
    }

    #[test]
    fn beri_nama_dan_koreksi() {
        let mut a = album();
        assert_eq!(a.orang(2).len(), 2);
        a.beri_nama_kelompok(0, "  Mama ");
        assert_eq!(a.nama_foto(0), vec!["Mama"]);
        assert_eq!(a.orang(2)[0].siapa, Siapa::Nama("Mama".into()));
        assert_eq!(a.orang(2)[0].foto, vec![0, 1]);
        // wajah tak dikenal di foto c diberi nama Mama lewat koreksi
        a.koreksi(2, 1, Some("Mama"));
        assert_eq!(a.orang(2)[0].foto, vec![0, 1, 2]);
        // foto b bukan Mama
        a.keluarkan(&Siapa::Nama("Mama".into()), 1);
        assert_eq!(a.orang(2)[0].foto, vec![0, 2]);
        assert_eq!(a.foto_bernama(), 2);
        // nama sama = digabung
        a.beri_nama_kelompok(1, "Bapak");
        a.ganti_nama("Bapak", Some("Mama"));
        assert_eq!(a.semua_nama(), vec!["Mama"]);
        assert_eq!(a.simpan.contoh["Mama"].len(), 2);
        // hapus nama: semua kembali tanpa nama, koreksi "Mama" ikut hilang
        a.ganti_nama("Mama", None);
        assert!(a.semua_nama().is_empty());
        assert_eq!(a.nama_foto(2), Vec::<String>::new());
    }

    #[test]
    fn nama_dari_dalam_foto() {
        let mut a = album();
        // wajah di kartu "Siapa ini?": seluruh kartu ikut bernama
        a.beri_nama_wajah(2, 0, "Bapak");
        assert_eq!(a.hasil.kelompok[1].nama.as_deref(), Some("Bapak"));
        assert_eq!(a.nama_wajah(0, 1).as_deref(), Some("Bapak"));
        // kartu sudah bernama: hanya wajah itu yang dibetulkan
        a.beri_nama_wajah(0, 1, "Budi");
        assert_eq!(a.nama_wajah(0, 1).as_deref(), Some("Budi"));
        assert_eq!(a.nama_wajah(2, 0).as_deref(), Some("Bapak"));
        // kartu campur aduk: hanya wajah itu
        a.hasil.kelompok[0].campur = true;
        a.beri_nama_wajah(1, 0, "Sari");
        assert_eq!(a.hasil.kelompok[0].nama, None);
        assert_eq!(a.nama_wajah(0, 0), None);
        assert_eq!(a.nama_wajah(1, 0).as_deref(), Some("Sari"));
    }

    #[test]
    fn rencana_dan_kenali() {
        let mut a = album();
        assert!(a.rencana_tag().is_empty());
        a.beri_nama_kelompok(1, "Sari;Dewi");
        let r = a.rencana_tag();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].1, vec!["Sari,Dewi"]);
        // sudah ditulis: tidak perlu lagi; lalu nama dihapus: perlu menghapus tag-nya
        for (p, n, _) in &r {
            a.simpan.ditulis.insert(p.to_string_lossy().into(), n.clone());
        }
        assert!(a.rencana_tag().is_empty());
        a.ganti_nama("Sari,Dewi", None);
        assert_eq!(a.rencana_tag().len(), 2);

        // nama tambahan sendiri: ikut di foto, di daftar orang, bisa diganti dan dikeluarkan
        a.ubah_manual(3, "Nenek");
        assert_eq!(a.nama_foto(3), vec!["Nenek".to_string()]);
        assert!(a.orang(1).iter().any(|o| o.siapa == Siapa::Nama("Nenek".into()) && o.foto == vec![3] && o.wajah.1 == TANPA_WAJAH));
        a.ganti_nama("Nenek", Some("Oma"));
        assert_eq!(a.nama_foto(3), vec!["Oma".to_string()]);
        a.keluarkan(&Siapa::Nama("Oma".into()), 3);
        assert!(a.nama_foto(3).is_empty() && a.simpan.manual.is_empty());
        assert_eq!(a.foto_tanpa_nama(), vec![0, 1, 2, 3]);
        // pindai ulang: kelompok dikenali dari contoh
        a.beri_nama_kelompok(0, "Mama");
        a.hasil.kelompok[0].nama = None;
        a.kenali_semua();
        assert_eq!(a.hasil.kelompok[0].nama.as_deref(), Some("Mama"));
        assert_eq!(a.hasil.kelompok[1].nama, None);
    }
}
