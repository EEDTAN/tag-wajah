//! Siapa ada di foto mana: gabungan hasil pindai, nama kelompok, dan koreksi pengguna. Tanpa tampilan, supaya mudah dites.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use crate::data::{Cache, Simpanan, kunci_wajah};
use crate::pindai::{Hasil, cukup_jelas, kenali, titik};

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
        let w = &self.hasil.foto[fi].wajah[wi];
        w.kel.filter(|_| !w.patung).and_then(|k| self.hasil.kelompok[k].nama.clone())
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
                        if let (Some(k), false) = (f.wajah[wi].kel, kor || f.wajah[wi].sembunyi) {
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
        // kartu kurang jelas di belakang
        t.sort_by_key(|o| (self.kurang_jelas(&o.siapa), std::cmp::Reverse(o.foto.len())));
        out.extend(t);
        out
    }

    /// Kemiripan wajah orang ini di tiap foto dengan rata-rata wajahnya yang lain: makin kecil makin meragukan.
    /// Foto yang namanya diisi sendiri tidak ada di hasil, karena sudah dipastikan pengguna.
    pub fn kemiripan_foto(&self, siapa: &Siapa, cache: &Cache) -> HashMap<usize, f32> {
        let mut wajah: Vec<(usize, bool, Vec<f32>)> = vec![]; // (foto, sudah dipastikan, sidik)
        let mut jelas: Vec<bool> = vec![];
        for (fi, f) in self.hasil.foto.iter().enumerate() {
            let Some(r) = cache.get(&f.path.to_string_lossy().to_string()) else { continue };
            for (wi, w) in r.wajah.iter().enumerate().take(f.wajah.len()) {
                let kor = self.simpan.koreksi.contains_key(&kunci_wajah(&f.path, wi));
                let milik = match siapa {
                    Siapa::Nama(n) => self.nama_wajah(fi, wi).as_deref() == Some(n),
                    Siapa::Kelompok(k) => !kor && f.wajah[wi].kel == Some(*k),
                };
                if milik {
                    let mut e: Vec<f32> = w.emb.iter().map(|v| v.to_f32()).collect();
                    let n = titik(&e, &e).sqrt().max(1e-9);
                    e.iter_mut().for_each(|v| *v /= n);
                    jelas.push(cukup_jelas(w));
                    wajah.push((fi, kor, e));
                }
            }
        }
        // wajah buram/kecil tidak ikut menentukan rata-rata, kecuali memang tidak ada yang jelas
        if jelas.iter().filter(|&&j| j).count() < 2 {
            jelas.fill(true);
        }
        let mut jumlah = vec![0f32; wajah.first().map_or(0, |w| w.2.len())];
        for ((_, _, e), _) in wajah.iter().zip(&jelas).filter(|(_, j)| **j) {
            jumlah.iter_mut().zip(e).for_each(|(a, b)| *a += b);
        }
        let mut hasil = HashMap::new();
        for ((fi, kor, e), j) in wajah.iter().zip(&jelas) {
            if *kor {
                continue;
            }
            // wajah ini sendiri tidak ikut dihitung sebagai pembanding
            let lain: Vec<f32> = if *j { jumlah.iter().zip(e).map(|(a, b)| a - b).collect() } else { jumlah.clone() };
            let s = titik(&lain, e) / titik(&lain, &lain).sqrt().max(1e-9);
            hasil.entry(*fi).and_modify(|v: &mut f32| *v = v.min(s)).or_insert(s);
        }
        hasil
    }

    /// Kartu wajah yang tidak jelas (menyamping, buram, tertutup, kecil).
    pub fn kurang_jelas(&self, s: &Siapa) -> bool {
        matches!(s, Siapa::Kelompok(k) if self.hasil.kelompok[*k].campur)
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
        for k in self.hasil.kelompok.iter_mut().filter(|k| !k.campur) {
            k.nama = kenali(&k.cent, &self.simpan.contoh);
        }
    }

    pub fn beri_nama_kelompok(&mut self, k: usize, nama: &str) {
        let Some(nama) = rapikan_nama(nama) else { return };
        if self.hasil.kelompok[k].campur {
            // wajah kurang jelas: namanya hanya untuk wajah di kartu ini, tidak dipakai menebak foto lain
            for (fi, wi) in self.hasil.kelompok[k].anggota.clone() {
                if !self.simpan.koreksi.contains_key(&kunci_wajah(&self.hasil.foto[fi].path, wi)) {
                    self.koreksi(fi, wi, Some(&nama));
                }
            }
            return;
        }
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
        let w = |kel| WajahFoto { bbox: [0.0, 0.0, 50.0, 50.0], kel, sembunyi: false, patung: false };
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

#[cfg(test)]
mod tes_urutan {
    use super::*;
    use crate::data::{Rekaman, WajahSimpan};
    use crate::pindai::{Foto, Kelompok, WajahFoto};

    #[test]
    fn wajah_paling_beda_paling_meragukan() {
        // sudut wajah: tiga mirip, satu jauh, satu jauh tapi sudah dipastikan sendiri
        let sudut = [0.0f32, 0.1, -0.1, 1.2, 1.3];
        let bbox = [0.0, 0.0, 90.0, 90.0];
        let mut cache = Cache::new();
        let mut foto = vec![];
        for (i, a) in sudut.iter().enumerate() {
            let emb = [a.cos(), a.sin()].map(half::f16::from_f32).to_vec();
            cache.insert(format!("{i}.jpg"), Rekaman { sig: (0, 0), gagal: false, wajah: vec![WajahSimpan { bbox, skor: 0.9, emb, benda: None, mutu: None }] });
            foto.push(Foto { path: format!("{i}.jpg").into(), wajah: vec![WajahFoto { bbox, kel: Some(0), sembunyi: false, patung: false }] });
        }
        let kelompok = vec![Kelompok { cent: vec![1.0, 0.0], anggota: (0..5).map(|i| (i, 0)).collect(), nama: Some("Ibu".into()), campur: false }];
        let mut a = Album { hasil: Hasil { foto, kelompok }, simpan: Simpanan::default() };
        a.koreksi(4, 0, Some("Ibu"));
        let k = a.kemiripan_foto(&Siapa::Nama("Ibu".into()), &cache);
        assert!(k.len() == 4 && !k.contains_key(&4));
        assert!((0..3).all(|i| k[&3] < k[&i]));
        // kartu yang belum bernama juga diurutkan
        a.simpan.koreksi.clear();
        a.hasil.kelompok[0].nama = None;
        assert_eq!(a.kemiripan_foto(&Siapa::Kelompok(0), &cache).len(), 5);
    }

    /// Wajah latar tidak jadi kartu, tapi ikut bernama begitu kartunya diberi nama.
    #[test]
    fn wajah_tersembunyi_ikut_kalau_bernama() {
        let foto = |i: usize, sembunyi| Foto { path: format!("{i}.jpg").into(), wajah: vec![WajahFoto { bbox: [0.0, 0.0, 9.0, 9.0], kel: Some(i / 2), sembunyi, patung: false }] };
        let kel = |a: usize| Kelompok { cent: vec![1.0], anggota: vec![(a, 0), (a + 1, 0)], nama: None, campur: false };
        let hasil = Hasil { foto: vec![foto(0, false), foto(1, true), foto(2, true), foto(3, true)], kelompok: vec![kel(0), kel(2)] };
        let mut a = Album { hasil, simpan: Simpanan::default() };
        let o = a.orang(1);
        assert!(o.len() == 1 && o[0].foto == vec![0]);
        a.beri_nama_kelompok(0, "Ibu");
        assert_eq!(a.orang(1)[0].foto, vec![0, 1]);
        // kartu kurang jelas: namanya hanya untuk wajah di kartu itu, tidak jadi contoh untuk menebak
        a.hasil.kelompok[1].campur = true;
        a.beri_nama_kelompok(1, "Bapak");
        a.kenali_semua();
        assert!(a.simpan.contoh.get("Bapak").is_none() && a.nama_foto(2) == ["Bapak"] && a.nama_foto(3) == ["Bapak"]);
        a.simpan.koreksi.clear();
        // patung di kartu yang bernama tidak ikut namanya, dan tidak jadi kartu sendiri
        a.hasil.foto[1].wajah[0].patung = true;
        assert!(a.orang(1).len() == 1 && a.orang(1)[0].foto == vec![0]);
    }

    /// Data sungguhan: di urutan ke berapa wajah yang pernah dikeluarkan pengguna ("Bukan dia")? 0% = paling atas.
    /// TW_DATA=<salinan data>, `cargo test --release posisi -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn posisi_yang_pernah_dikeluarkan() {
        let simpan = Simpanan::muat();
        let cache = crate::data::muat_cache();
        let folder = simpan.folder.clone().unwrap();
        let mut daftar: Vec<PathBuf> = cache.keys().map(PathBuf::from).filter(|p| p.starts_with(&folder)).collect();
        daftar.sort();
        let mut a = Album { hasil: crate::pindai::kelompokkan(&daftar, &cache, &|_| {}), simpan };
        a.kenali_semua();
        let salah: BTreeSet<usize> = (0..daftar.len()).filter(|&fi| (0..a.hasil.foto[fi].wajah.len()).any(|wi| a.simpan.koreksi.get(&kunci_wajah(&daftar[fi], wi)).is_some_and(|k| k.is_none()))).collect();
        // anggap belum pernah dikoreksi
        let kor = std::mem::take(&mut a.simpan.koreksi);
        let mut persen = vec![];
        for k in 0..a.hasil.kelompok.len() {
            let keluar: Vec<usize> = a.hasil.kelompok[k].anggota.iter().filter(|&&(fi, wi)| kor.get(&kunci_wajah(&daftar[fi], wi)).is_some_and(|v| v.is_none())).map(|w| w.0).collect();
            if keluar.is_empty() || a.hasil.kelompok[k].anggota.len() < 10 {
                continue;
            }
            let m = a.kemiripan_foto(&Siapa::Kelompok(k), &cache);
            for fi in keluar {
                persen.push(100 * m.values().filter(|v| **v < m[&fi]).count() / m.len());
            }
        }
        persen.sort();
        println!("U foto dikoreksi={} diukur={} posisi%={persen:?}", salah.len(), persen.len());
        let t = std::time::Instant::now();
        let besar = a.orang(1).into_iter().max_by_key(|o| o.foto.len()).unwrap();
        a.kemiripan_foto(&besar.siapa, &cache);
        println!("U terbesar={} foto, hitung {:?}", besar.foto.len(), t.elapsed());
    }
}
