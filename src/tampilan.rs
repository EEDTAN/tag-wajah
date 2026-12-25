//! Tampilan: latar merah muda pucat, kartu merah muda, panel marun dengan tonjolan melengkung, tombol peach.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, FontFamily, FontId, Id, Key, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    TextEdit, TextureHandle, TextureOptions, Ui, UiBuilder, pos2, vec2,
};

use crate::data::{Cache, Simpanan, muat_cache, simpan_cache};
use crate::logika::{Album, Orang, Siapa, TANPA_WAJAH};
use crate::pindai::{Hasil, Pesan};

// ---------------- warna ----------------

const fn w(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
const LATAR: Color32 = w(0xECDFDD);
const KARTU: Color32 = w(0xFBF7F6);
const PINK: Color32 = w(0xF6DEDC);
const PINK_TUA: Color32 = w(0xF0CDCB);
const KRIM: Color32 = w(0xF8EEE9);
const MARUN: Color32 = w(0x5A0A29);
const MARUN_TERANG: Color32 = w(0x86163F);
const PEACH: Color32 = w(0xF9C99A);
const TEKS: Color32 = w(0x2B1422);
const TEKS2: Color32 = w(0x6D5A62);
const PUCAT: Color32 = w(0xA8959C);
const PINK_TEKS: Color32 = w(0xE8BFCB);

const LEBAR_PANEL: f32 = 380.0;
/// Skala kartu orang untuk ukuran besar, sedang, kecil.
const SKALA_KARTU: [f32; 3] = [1.0, 0.78, 0.58];

/// Wajah yang muncul sekali pun tetap ditampilkan, supaya setiap orang bisa diberi nama.
const MIN_WAJAH: usize = 1;

fn huruf(ukuran: f32, gaya: u8) -> FontId {
    FontId::new(
        ukuran,
        match gaya {
            2 => FontFamily::Name("tebal".into()),
            1 => FontFamily::Name("sedang".into()),
            _ => FontFamily::Proportional,
        },
    )
}

fn ribuan(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

pub fn pasang_gaya(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
    let mut ada = vec![];
    for (nama, file) in [("biasa", "segoeui.ttf"), ("sedang", "seguisb.ttf"), ("tebal", "segoeuib.ttf"), ("simbol", "seguisym.ttf")] {
        if let Ok(b) = std::fs::read(dir.join(file)) {
            fonts.font_data.insert(nama.into(), Arc::new(egui::FontData::from_owned(b)));
            ada.push(nama);
        }
    }
    let bawaan = fonts.families[&FontFamily::Proportional].clone();
    let keluarga = |utama: &str| -> Vec<String> {
        let mut v: Vec<String> = [utama, "biasa", "simbol"].iter().filter(|n| ada.contains(n)).map(|s| s.to_string()).collect();
        v.dedup();
        v.extend(bawaan.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Proportional, keluarga("biasa"));
    fonts.families.insert(FontFamily::Name("sedang".into()), keluarga("sedang"));
    fonts.families.insert(FontFamily::Name("tebal".into()), keluarga("tebal"));
    ctx.set_fonts(fonts);
    let mut v = egui::Visuals::light();
    v.panel_fill = LATAR;
    v.selection.bg_fill = PEACH;
    v.selection.stroke = Stroke::new(1.0, MARUN);
    v.text_cursor.stroke = Stroke::new(2.0, MARUN);
    ctx.set_visuals(v);
    // batang scroll lebar dan selalu terlihat
    ctx.all_styles_mut(|s| {
        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 12.0,
            handle_min_length: 48.0,
            bar_inner_margin: 6.0,
            foreground_color: true,
            dormant_background_opacity: 0.35,
            active_background_opacity: 0.5,
            interact_background_opacity: 0.6,
            dormant_handle_opacity: 0.45,
            active_handle_opacity: 0.65,
            interact_handle_opacity: 0.85,
            ..egui::style::ScrollStyle::solid()
        };
    });
}

// ---------------- gambar kecil di latar belakang ----------------

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Kunci {
    /// gambar kecil persegi untuk daftar foto
    Kotak(usize),
    /// potongan wajah (foto, wajah)
    Wajah(usize, usize),
    /// foto setengah ukuran asli, koordinat wajah cocok dengan gambar ini
    Penuh(usize),
}

/// Gambar yang ditunggu. Yang terlihat di layar didahulukan; yang sudah lewat digulir dibuang.
#[derive(Default)]
struct Antrean {
    tunggu: HashMap<Kunci, Kerja>,
    /// sedang dibaca, atau gagal dibaca (tidak dicoba lagi)
    jalan: HashSet<Kunci>,
    gagal: usize,
    tutup: bool,
}

struct Kerja {
    path: PathBuf,
    bbox: Option<[f32; 4]>,
    terlihat: bool,
    frame: u64,
}

struct Pemuat {
    ctx: egui::Context,
    rx: Receiver<(Kunci, Option<ColorImage>)>,
    antrean: Arc<(Mutex<Antrean>, Condvar)>,
    tex: HashMap<Kunci, (TextureHandle, u64)>,
    frame: u64,
}

impl Drop for Pemuat {
    fn drop(&mut self) {
        self.antrean.0.lock().unwrap().tutup = true;
        self.antrean.1.notify_all();
    }
}

fn pekerja(antrean: Arc<(Mutex<Antrean>, Condvar)>, tx: Sender<(Kunci, Option<ColorImage>)>, ctx: egui::Context) {
    loop {
        let (k, kerja) = {
            let mut a = antrean.0.lock().unwrap();
            loop {
                if a.tutup {
                    return;
                }
                // terlihat dulu, lalu permintaan terbaru, lalu urutan di layar
                let pilih = a.tunggu.iter().max_by_key(|(k, j)| (j.terlihat, j.frame, std::cmp::Reverse(**k))).map(|(k, _)| *k);
                if let Some(k) = pilih {
                    let j = a.tunggu.remove(&k).unwrap();
                    a.jalan.insert(k);
                    break (k, j);
                }
                a = antrean.1.wait(a).unwrap();
            }
        };
        // foto yang rusak tidak boleh mematikan pekerja
        let g = std::panic::catch_unwind(|| match k {
            Kunci::Kotak(_) => crate::gambar::ambil(&kerja.path, None),
            Kunci::Wajah(..) => kerja.bbox.and_then(|b| crate::gambar::ambil(&kerja.path, Some(&b))),
            Kunci::Penuh(_) => crate::wajah::baca(&kerja.path),
        });
        if tx.send((k, g.ok().flatten().map(|g| ColorImage::from_rgb([g.w, g.h], &g.px)))).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

impl Pemuat {
    fn baru(ctx: egui::Context) -> Pemuat {
        let (tx, rx) = channel();
        let antrean: Arc<(Mutex<Antrean>, Condvar)> = Default::default();
        for _ in 0..6 {
            let (a, tx, ctx) = (antrean.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || pekerja(a, tx, ctx));
        }
        Pemuat { ctx, rx, antrean, tex: HashMap::new(), frame: 0 }
    }

    fn kosongkan(&mut self) {
        *self = Pemuat::baru(self.ctx.clone());
    }

    fn ambil(&mut self, k: Kunci, album: &Album) -> Option<TextureHandle> {
        self.minta(k, album, true)
    }

    /// `terlihat` = false: dimuat lebih awal karena sebentar lagi tergulir ke layar.
    fn minta(&mut self, k: Kunci, album: &Album, terlihat: bool) -> Option<TextureHandle> {
        if let Some((t, f)) = self.tex.get_mut(&k) {
            *f = self.frame;
            return Some(t.clone());
        }
        let mut a = self.antrean.0.lock().unwrap();
        if a.jalan.contains(&k) {
            return None;
        }
        let frame = self.frame;
        if let Some(j) = a.tunggu.get_mut(&k) {
            // kunci yang sama bisa diminta dua tempat dalam satu frame
            j.terlihat = terlihat || j.terlihat && j.frame == frame;
            j.frame = frame;
            return None;
        }
        let (fi, wi) = match k {
            Kunci::Kotak(f) | Kunci::Penuh(f) => (f, 0),
            Kunci::Wajah(f, w) => (f, w),
        };
        let foto = album.hasil.foto.get(fi)?;
        a.tunggu.insert(k, Kerja { path: foto.path.clone(), bbox: foto.wajah.get(wi).map(|w| w.bbox), terlihat, frame });
        self.antrean.1.notify_one();
        None
    }

    /// Masukkan gambar yang sudah selesai dibaca, buang yang lama tidak terlihat.
    fn terima(&mut self, ctx: &egui::Context) {
        let mut a = self.antrean.0.lock().unwrap();
        // tidak diminta lagi di frame sebelumnya: sudah tergulir lewat
        a.tunggu.retain(|_, j| j.frame >= self.frame);
        self.frame += 1;
        while let Ok((k, img)) = self.rx.try_recv() {
            if let Some(img) = img {
                let t = ctx.load_texture(format!("{k:?}"), img, TextureOptions::LINEAR);
                self.tex.insert(k, (t, self.frame));
                a.jalan.remove(&k);
                ctx.request_repaint();
            } else {
                a.gagal += 1;
            }
        }
        drop(a);
        if self.tex.len() > 1000 {
            let mut umur: Vec<(u64, Kunci)> = self.tex.iter().map(|(k, (_, f))| (*f, *k)).collect();
            umur.sort();
            for (_, k) in umur.into_iter().take(300) {
                self.tex.remove(&k);
            }
        }
        let frame = self.frame;
        self.tex.retain(|k, (_, f)| !matches!(k, Kunci::Penuh(_)) || *f + 2 >= frame);
    }

    fn sibuk(&self) -> bool {
        let a = self.antrean.0.lock().unwrap();
        !a.tunggu.is_empty() || a.jalan.len() > a.gagal
    }
}

/// Belum terlihat, tapi paling jauh satu setengah layar lagi.
fn hampir_terlihat(ui: &Ui, r: Rect) -> bool {
    let c = ui.clip_rect();
    c.expand2(vec2(0.0, c.height() * 1.5)).intersects(r)
}

impl std::fmt::Debug for Kunci {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Kunci::Kotak(a) => write!(f, "kotak-{a}"),
            Kunci::Wajah(a, b) => write!(f, "wajah-{a}-{b}"),
            Kunci::Penuh(a) => write!(f, "penuh-{a}"),
        }
    }
}

// ---------------- bentuk dan ikon ----------------

/// Panel marun: kotak bersudut bulat dengan tonjolan melengkung di tengah atas (seperti gambar contoh), warna bergradasi.
fn panel_tonjolan(p: &egui::Painter, r: Rect, sudut: f32, tonjol: f32, atas: Color32, bawah: Color32) {
    let lebar_tonjol = 170.0_f32.min(r.width() * 0.5);
    let bahu = 46.0;
    let tinggi = |x: f32| -> (f32, f32) {
        let dx = (x - r.center().x).abs();
        let s = if dx < lebar_tonjol / 2.0 - bahu {
            1.0
        } else if dx < lebar_tonjol / 2.0 + bahu {
            let t = (dx - (lebar_tonjol / 2.0 - bahu)) / (2.0 * bahu);
            0.5 * (1.0 + (std::f32::consts::PI * t).cos())
        } else {
            0.0
        };
        let tepi = (x - r.left()).min(r.right() - x);
        let lengkung = if tepi < sudut { sudut - (sudut * sudut - (sudut - tepi).powi(2)).max(0.0).sqrt() } else { 0.0 };
        (r.top() + tonjol - tonjol * s + lengkung, r.bottom() - lengkung)
    };
    let warna = |y: f32| atas.lerp_to_gamma(bawah, ((y - r.top()) / r.height()).clamp(0.0, 1.0));
    let mut mesh = egui::epaint::Mesh::default();
    let mut garis_atas = vec![];
    let mut garis_bawah = vec![];
    let n = (r.width() / 2.0).ceil() as usize;
    for i in 0..=n {
        let x = r.left() + r.width() * i as f32 / n as f32;
        let (ya, yb) = tinggi(x);
        mesh.colored_vertex(pos2(x, ya), warna(ya));
        mesh.colored_vertex(pos2(x, yb), warna(yb));
        garis_atas.push(pos2(x, ya));
        garis_bawah.push(pos2(x, yb));
        if i > 0 {
            let b = (i as u32) * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    p.add(Shape::mesh(mesh));
    // tepi dihaluskan dengan garis tipis berwarna sama
    p.add(Shape::line(garis_atas, Stroke::new(1.0, atas)));
    p.add(Shape::line(garis_bawah, Stroke::new(1.0, bawah)));
    // pegangan kecil di atas tonjolan
    let c = pos2(r.center().x, r.top() + 9.0);
    p.rect_filled(Rect::from_center_size(c, vec2(44.0, 4.0)), 2.0, Color32::from_white_alpha(70));
}

fn bayangan(p: &egui::Painter, r: Rect, sudut: f32, kuat: f32) {
    let s = egui::Shadow { offset: [0, 10], blur: 34, spread: 0, color: Color32::from_rgba_unmultiplied(120, 40, 60, (34.0 * kuat) as u8) };
    p.add(s.as_shape(r, CornerRadius::same(sudut as u8)));
}

enum Ikon {
    Panah,
    Kembali,
    Centang,
    Silang,
    Folder,
    Cari,
    Kiri,
    Kanan,
    Tiga,
}

fn ikon(p: &egui::Painter, c: Pos2, ukuran: f32, jenis: Ikon, warna: Color32) {
    let s = ukuran / 2.0;
    let st = Stroke::new((ukuran / 9.0).max(1.6), warna);
    let garis = |pts: Vec<Pos2>| p.add(Shape::line(pts, st));
    match jenis {
        Ikon::Panah => {
            garis(vec![c + vec2(-s, 0.0), c + vec2(s, 0.0)]);
            garis(vec![c + vec2(s * 0.4, -s * 0.55), c + vec2(s, 0.0), c + vec2(s * 0.4, s * 0.55)]);
        }
        Ikon::Kembali | Ikon::Kiri => {
            garis(vec![c + vec2(s * 0.3, -s * 0.7), c + vec2(-s * 0.4, 0.0), c + vec2(s * 0.3, s * 0.7)]);
        }
        Ikon::Kanan => {
            garis(vec![c + vec2(-s * 0.3, -s * 0.7), c + vec2(s * 0.4, 0.0), c + vec2(-s * 0.3, s * 0.7)]);
        }
        Ikon::Tiga => {
            for dx in [-0.75, 0.0, 0.75] {
                let o = vec2(s * dx, 0.0);
                garis(vec![c + o + vec2(-s * 0.22, -s * 0.45), c + o + vec2(s * 0.22, 0.0), c + o + vec2(-s * 0.22, s * 0.45)]);
            }
        }
        Ikon::Centang => {
            garis(vec![c + vec2(-s * 0.7, 0.0), c + vec2(-s * 0.2, s * 0.5), c + vec2(s * 0.75, -s * 0.55)]);
        }
        Ikon::Silang => {
            garis(vec![c + vec2(-s * 0.6, -s * 0.6), c + vec2(s * 0.6, s * 0.6)]);
            garis(vec![c + vec2(-s * 0.6, s * 0.6), c + vec2(s * 0.6, -s * 0.6)]);
        }
        Ikon::Folder => {
            let r = Rect::from_center_size(c + vec2(0.0, s * 0.1), vec2(ukuran, ukuran * 0.72));
            p.rect_stroke(r, 3.0, st, StrokeKind::Middle);
            garis(vec![r.left_top() + vec2(0.0, 0.0), r.left_top() + vec2(0.0, -s * 0.25), r.left_top() + vec2(s * 0.7, -s * 0.25), r.left_top() + vec2(s * 0.85, 0.0)]);
        }
        Ikon::Cari => {
            p.circle_stroke(c + vec2(-s * 0.15, -s * 0.15), s * 0.55, st);
            garis(vec![c + vec2(s * 0.25, s * 0.25), c + vec2(s * 0.75, s * 0.75)]);
        }
    }
}

/// Tombol pil marun dengan lingkaran peach berisi ikon di kanan (seperti "Add To Cart").
fn tombol_pil(ui: &mut Ui, r: Rect, teks: &str, jenis: Ikon, aktif: bool, terang: bool) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(("pil", teks)), if aktif { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let hover = ui.ctx().animate_bool(resp.id, aktif && resp.hovered());
    let (isi, warna_teks) = if terang { (Color32::WHITE, TEKS) } else { (MARUN, Color32::WHITE) };
    let isi = if aktif { isi } else { isi.gamma_multiply(0.55) };
    bayangan(p, r, r.height() / 2.0, 0.6 + hover);
    p.rect_filled(r, r.height() / 2.0, isi);
    p.text(r.left_center() + vec2(26.0, 0.0), Align2::LEFT_CENTER, teks, huruf(17.0, 1), warna_teks);
    let d = r.height() - 12.0;
    let lingkar = Rect::from_center_size(pos2(r.right() - 6.0 - d * 0.75 - 6.0 * hover, r.center().y), vec2(d * 1.5, d));
    p.rect_filled(lingkar, d / 2.0, if aktif { PEACH } else { PEACH.gamma_multiply(0.6) });
    ikon(p, lingkar.center(), d * 0.42, jenis, MARUN);
    if aktif {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Pil filter seperti "All / Ice-Cream" di gambar contoh.
fn pil(ui: &mut Ui, teks: &str, angka: Option<usize>, pilih: bool, gelap: bool) -> egui::Response {
    let galeri = ui.painter().layout_no_wrap(teks.to_string(), huruf(15.0, if pilih { 1 } else { 0 }), TEKS);
    let lebar_angka = angka.map_or(0.0, |n| 14.0 + 9.0 * ribuan(n).len() as f32);
    let (r, resp) = ui.allocate_exact_size(vec2(galeri.size().x + 40.0 + lebar_angka, 46.0), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    let (isi, warna) = match (pilih, gelap) {
        (true, true) => (MARUN, Color32::WHITE),
        (true, false) => (PINK_TUA, MARUN),
        _ => (KRIM.lerp_to_gamma(PINK, hover * 0.6), TEKS),
    };
    p.rect_filled(r, 23.0, isi);
    p.text(r.left_center() + vec2(20.0, 0.0), Align2::LEFT_CENTER, teks, huruf(15.0, if pilih { 1 } else { 0 }), warna);
    if let Some(n) = angka {
        let b = Rect::from_min_size(pos2(r.right() - 14.0 - lebar_angka + 6.0, r.center().y - 12.0), vec2(lebar_angka - 6.0, 24.0));
        p.rect_filled(b, 12.0, if pilih { Color32::from_white_alpha(if gelap { 40 } else { 150 }) } else { PINK });
        p.text(b.center(), Align2::CENTER_CENTER, ribuan(n), huruf(13.0, 1), warna);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Wajah dalam lingkaran dengan cincin putih; kalau gambar belum siap, lingkaran polos.
fn wajah_bulat(ui: &Ui, tex: Option<&TextureHandle>, c: Pos2, rad: f32, cincin: Color32) {
    let p = ui.painter();
    p.circle_filled(c, rad + 4.0, cincin);
    let r = Rect::from_center_size(c, vec2(rad * 2.0, rad * 2.0));
    match tex {
        Some(t) => {
            egui::Image::new((t.id(), r.size())).corner_radius(CornerRadius::same(rad.min(127.0) as u8)).paint_at(ui, r);
        }
        None => {
            p.circle_filled(c, rad, PINK_TUA);
        }
    }
}

/// Ui anak di kotak tertentu tanpa menggeser kursor tata letak induknya.
/// Gambar kartu orang: potongan wajah, atau seluruh foto untuk nama yang ditambahkan sendiri.
fn kunci_kartu(w: (usize, usize)) -> Kunci {
    if w.1 == TANPA_WAJAH { Kunci::Kotak(w.0) } else { Kunci::Wajah(w.0, w.1) }
}

fn di<R>(ui: &mut Ui, r: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut anak = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
    f(&mut anak)
}

fn taruh(ui: &mut Ui, r: Rect, w: impl egui::Widget) -> egui::Response {
    let mut anak = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
    anak.add_sized(r.size(), w)
}

// ---------------- aplikasi ----------------

#[derive(Clone, PartialEq)]
enum Halaman {
    Orang,
    Detail(Siapa),
    Cari,
}

#[derive(Clone, Copy, PartialEq)]
enum Saring {
    Semua,
    Belum,
    /// wajah menyamping, buram, tertutup: ditandai sendiri
    Kabur,
    Sudah,
    /// foto yang belum ada namanya sama sekali
    TanpaNama,
}

struct Proses {
    judul: String,
    n: usize,
    total: usize,
    unduh: Option<(u64, u64)>,
    /// sedang mengelompokkan wajah: bagian yang sudah selesai (0-1), `total` = jumlah foto
    kelompok: Option<f32>,
}

/// Ringkasan yang dihitung ulang hanya saat data berubah.
struct Ringkas {
    orang: Vec<Orang>,
    tertunda: usize,
    /// foto yang belum ditulis per nama
    tertunda_nama: HashMap<String, usize>,
    bernama: usize,
    tanpa_kolom: usize,
    tanpa_nama: Vec<usize>,
}

struct Lihat {
    daftar: Vec<usize>,
    pos: usize,
    menu: Option<usize>,
    isian: String,
}

enum HasilTulis {
    Progres(usize),
    Selesai(Vec<(PathBuf, Result<Vec<String>, String>)>),
}

pub struct App {
    ctx: egui::Context,
    album: Album,
    cache: Option<Cache>,
    halaman: Halaman,
    saring: Saring,
    isian: HashMap<usize, String>,
    /// kartu "Siapa ini?" yang daftar namanya sedang terbuka (nomor kelompok)
    daftar_nama: Option<usize>,
    isian_detail: String,
    /// kemiripan tiap foto di halaman orang, dihitung sekali saat dibuka supaya urutannya tidak teracak setelah "Bukan dia"
    kemiripan: HashMap<usize, f32>,
    cari: BTreeSet<String>,
    lihat: Option<Lihat>,
    proses: Option<Proses>,
    rx_pindai: Option<Receiver<Pesan>>,
    rx_tulis: Option<Receiver<HasilTulis>>,
    pemuat: Pemuat,
    /// menghentikan thread yang melengkapi gambar kecil di latar belakang
    henti_gambar: Arc<AtomicBool>,
    /// folder sudah dipilih sejak app dibuka; sebelum itu tidak ada foto yang dibaca
    dipilih: bool,
    toast: Option<(String, f64)>,
    galat: Option<String>,
    versi: u64,
    ringkas: Option<(u64, Ringkas)>,
    demo: Option<Demo>,
}

/// Yang diminta lewat kartu orang.
enum AksiKartu {
    Buka,
    Nama(String),
}

struct Demo {
    shot: Option<PathBuf>,
    frame: u32,
}

impl App {
    fn kosong(ctx: egui::Context, simpan: Simpanan) -> App {
        pasang_gaya(&ctx);
        let pemuat = Pemuat::baru(ctx.clone());
        App {
            ctx,
            album: Album { hasil: Hasil::default(), simpan },
            cache: None,
            halaman: Halaman::Orang,
            saring: Saring::Semua,
            isian: HashMap::new(),
            daftar_nama: None,
            isian_detail: String::new(),
            kemiripan: HashMap::new(),
            cari: BTreeSet::new(),
            lihat: None,
            proses: None,
            rx_pindai: None,
            rx_tulis: None,
            pemuat,
            henti_gambar: Default::default(),
            dipilih: false,
            toast: None,
            galat: None,
            versi: 0,
            ringkas: None,
            demo: None,
        }
    }

    pub fn new(cc: &eframe::CreationContext) -> App {
        let mut app = App::kosong(cc.egui_ctx.clone(), Simpanan::muat());
        if let Ok(d) = std::env::var("TW_DEMO") {
            app.muat_demo(&PathBuf::from(d));
        } else if std::env::var_os("TW_LANJUT").is_some() {
            app.lanjutkan(); // untuk uji: seperti menekan "Lanjutkan folder terakhir"
        }
        if app.demo.is_none()
            && let Ok(f) = std::env::var("TW_SHOT")
        {
            app.demo = Some(Demo { shot: Some(PathBuf::from(f)), frame: 0 });
        }
        app
    }

    /// Uji tanpa mouse setelah memindai: TW_NAMA="0=Mama,1=Bapak" (urutan kartu), TW_TULIS=1 lalu tulis tag.
    fn uji_setelah_pindai(&mut self) {
        if self.demo.is_none() {
            return;
        }
        if let Ok(s) = std::env::var("TW_NAMA") {
            self.versi += 1;
            let orang: Vec<Siapa> = self.ringkas().orang.iter().map(|o| o.siapa.clone()).collect();
            for bagian in s.split(',') {
                if let Some((i, n)) = bagian.split_once('=')
                    && let Some(Siapa::Kelompok(k)) = i.trim().parse::<usize>().ok().and_then(|i| orang.get(i))
                {
                    self.album.beri_nama_kelompok(*k, n);
                }
            }
            self.berubah();
        }
        if std::env::var("TW_TULIS").is_ok() {
            self.mulai_tulis();
        }
        self.terapkan_hook();
    }

    fn berubah(&mut self) {
        self.versi += 1;
        self.album.simpan.simpan();
    }

    fn ringkas(&mut self) -> &Ringkas {
        if self.ringkas.as_ref().is_none_or(|(v, _)| *v != self.versi) {
            let orang = self.album.orang(MIN_WAJAH);
            let rencana = self.album.rencana_tag();
            let mut tertunda_nama: HashMap<String, usize> = HashMap::new();
            for (_, nama, dulu) in &rencana {
                for n in nama.iter().filter(|n| !dulu.contains(n)) {
                    *tertunda_nama.entry(n.clone()).or_default() += 1;
                }
            }
            let r = Ringkas { tertunda: rencana.len(), tertunda_nama, bernama: self.album.foto_bernama(), tanpa_kolom: self.album.tanpa_kolom_tag(), tanpa_nama: self.album.foto_tanpa_nama(), orang };
            self.ringkas = Some((self.versi, r));
        }
        &self.ringkas.as_ref().unwrap().1
    }

    fn mulai_pindai(&mut self, folder: PathBuf) {
        self.henti_gambar.store(true, Ordering::Relaxed);
        let (tx, rx) = channel();
        let mut cache = self.cache.take().unwrap_or_else(muat_cache);
        self.proses = Some(Proses { judul: "Membuka album…".into(), n: 0, total: 0, unduh: None, kelompok: None });
        self.rx_pindai = Some(rx);
        self.dipilih = true;
        self.album.simpan.folder = Some(folder.clone());
        let contoh = self.album.simpan.contoh.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let kirim = |m: Pesan| {
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            let muat = || {
                if !crate::model::ada() {
                    crate::model::unduh(&|a, b| kirim(Pesan::Unduh(a, b)))?;
                }
                crate::wajah::Mesin::muat(&crate::model::folder_model())
            };
            match crate::pindai::pindai(&folder, &muat, &contoh, &kirim, &mut cache) {
                Ok(h) => kirim(Pesan::Selesai(Box::new(h), cache)),
                Err(e) => kirim(Pesan::Gagal(e)),
            }
        });
    }

    fn lanjutkan(&mut self) {
        match self.album.simpan.folder.clone() {
            Some(f) if f.is_dir() => self.mulai_pindai(f),
            Some(f) => self.toast = Some((format!("Folder {} tidak ditemukan. Harddisknya sudah tersambung?", f.display()), self.ctx.input(|i| i.time))),
            None => {}
        }
    }

    fn pilih_folder(&mut self) {
        if let Some(f) = rfd::FileDialog::new().set_title("Pilih folder foto").pick_folder() {
            self.mulai_pindai(f);
        }
    }

    fn terima_pesan(&mut self) {
        let Some(rx) = &self.rx_pindai else { return };
        while let Ok(m) = rx.try_recv() {
            match m {
                Pesan::Unduh(a, b) => {
                    if let Some(p) = &mut self.proses {
                        p.judul = "Mengunduh pengenal wajah…".into();
                        p.kelompok = None;
                        p.unduh = Some((a, b));
                    }
                }
                Pesan::Progres(n, total) => {
                    if let Some(p) = &mut self.proses {
                        p.judul = if total == 0 { "Membuka album…".into() } else { "Membaca wajah di foto…".into() };
                        p.unduh = None;
                        p.n = n;
                        p.total = total;
                    }
                }
                Pesan::Kelompok(total, f) => {
                    if let Some(p) = &mut self.proses {
                        p.judul = "Mengelompokkan wajah…".into();
                        p.unduh = None;
                        p.total = total;
                        p.kelompok = Some(f);
                    }
                }
                Pesan::Periksa(n, total) => {
                    if let Some(p) = &mut self.proses {
                        p.judul = "Menyaring patung dan gambar…".into();
                        p.unduh = None;
                        p.kelompok = None;
                        p.n = n;
                        p.total = total;
                    }
                }
                Pesan::Selesai(h, cache) => {
                    self.album.hasil = *h;
                    let (daftar, henti) = (crate::gambar::daftar(&self.album.hasil.foto, &cache), Arc::new(AtomicBool::new(false)));
                    self.henti_gambar = henti.clone();
                    std::thread::spawn(move || crate::gambar::lengkapi(&daftar, 2, &henti));
                    self.album.kenali_semua();
                    self.album.kunci_tertulis();
                    self.album.cocokkan(&cache);
                    self.cache = Some(cache);
                    self.pemuat.kosongkan();
                    self.isian.clear();
                    self.halaman = Halaman::Orang;
                    self.proses = None;
                    self.rx_pindai = None;
                    self.berubah();
                    self.uji_setelah_pindai();
                    return;
                }
                Pesan::Gagal(e) => {
                    self.galat = Some(e);
                    self.proses = None;
                    self.rx_pindai = None;
                    return;
                }
            }
        }
    }

    /// Beri nama kartu, lalu langsung cari wajah kurang jelas yang mirip orang itu.
    fn beri_nama_kartu(&mut self, k: usize, nama: &str) {
        self.album.beri_nama_kelompok(k, nama);
        if let Some(c) = &self.cache {
            self.album.cocokkan(c);
        }
    }

    fn mulai_tulis(&mut self) {
        let rencana = self.album.rencana_tag();
        if rencana.is_empty() {
            return;
        }
        self.henti_gambar.store(true, Ordering::Relaxed); // jangan membaca foto yang sedang ditulis
        let (tx, rx) = channel();
        self.rx_tulis = Some(rx);
        self.proses = Some(Proses { judul: "Menulis nama ke tag foto…".into(), n: 0, total: rencana.len(), unduh: None, kelompok: None });
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            crate::tag::siapkan_thread();
            let mut hasil = vec![];
            let tulis = |p: &PathBuf, nama: &[String], dulu: &[String]| {
                crate::tag::baca(p).and_then(|lama| {
                    let baru = crate::tag::gabung(&lama, dulu, nama);
                    if baru != lama { crate::tag::tulis(p, &baru) } else { Ok(()) }
                })
            };
            let mut ulang = vec![];
            for (i, (p, nama, dulu)) in rencana.into_iter().enumerate() {
                let r = tulis(&p, &nama, &dulu);
                if r.is_err() {
                    ulang.push((hasil.len(), nama.clone(), dulu));
                }
                hasil.push((p, r.map(|_| nama)));
                let _ = tx.send(HasilTulis::Progres(i + 1));
                ctx.request_repaint();
            }
            // yang gagal dicoba sekali lagi: file yang tadi sedang dibuka program lain mungkin sudah bebas
            for (i, nama, dulu) in ulang {
                let (p, r) = &mut hasil[i];
                let baru = tulis(p, &nama, &dulu);
                *r = match baru {
                    Ok(()) => Ok(nama),
                    Err(_) if crate::tag::webp(p) => Err("isinya WebP, jenis foto ini tidak bisa diberi tag".into()),
                    Err(e) => Err(e),
                };
            }
            let _ = tx.send(HasilTulis::Selesai(hasil));
            ctx.request_repaint();
        });
    }

    fn terima_tulis(&mut self) {
        let Some(rx) = &self.rx_tulis else { return };
        while let Ok(m) = rx.try_recv() {
            match m {
                HasilTulis::Progres(n) => {
                    if let Some(p) = &mut self.proses {
                        p.n = n;
                    }
                }
                HasilTulis::Selesai(h) => {
                    let (mut ok, mut gagal) = (0, vec![]);
                    let mut cache = self.cache.take().unwrap_or_else(muat_cache);
                    for (p, r) in h {
                        let k = p.to_string_lossy().to_string();
                        match r {
                            Ok(nama) => {
                                ok += 1;
                                if nama.is_empty() {
                                    self.album.simpan.ditulis.remove(&k);
                                } else {
                                    self.album.simpan.ditulis.insert(k.clone(), nama);
                                }
                                // file berubah karena tag: catat ukuran/waktu barunya supaya tidak dibaca ulang
                                if let (Some(c), Some(s)) = (cache.get_mut(&k), crate::data::sig(&p)) {
                                    c.sig = s;
                                }
                            }
                            Err(e) => gagal.push(format!("{k}\r\n    {}\r\n", e.trim())),
                        }
                    }
                    let _ = simpan_cache(&cache);
                    self.cache = Some(cache);
                    self.proses = None;
                    self.rx_tulis = None;
                    let mut t = format!("{} foto sudah diberi tag nama", ribuan(ok));
                    self.album.kunci_tertulis();
                    if !gagal.is_empty() {
                        t += &format!(" · {} foto gagal, daftarnya dibuka di Notepad", ribuan(gagal.len()));
                        let f = crate::data::folder_data().join("foto-gagal-diberi-tag.txt");
                        if std::fs::write(&f, format!("\u{feff}{}", gagal.join("\r\n"))).is_ok() {
                            let _ = std::process::Command::new("notepad.exe").arg(f).spawn();
                        }
                    }
                    self.toast = Some((t, self.ctx.input(|i| i.time)));
                    self.berubah();
                    return;
                }
            }
        }
    }

    // ---------------- mode demo (gambar layar untuk README, tanpa wajah sungguhan) ----------------

    /// TW_DEMO=<folder berisi demo.json>: data contoh tanpa mesin wajah. TW_SHOT=<png>: simpan gambar layar lalu tutup.
    fn muat_demo(&mut self, folder: &std::path::Path) {
        #[derive(serde::Deserialize)]
        struct W {
            bbox: [f32; 4],
            orang: usize,
        }
        #[derive(serde::Deserialize)]
        struct F {
            file: String,
            wajah: Vec<W>,
        }
        #[derive(serde::Deserialize)]
        struct D {
            foto: Vec<F>,
            nama: Vec<Option<String>>,
            #[serde(default)]
            ditulis: usize,
        }
        let Ok(d) = std::fs::read_to_string(folder.join("demo.json")).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str::<D>(&s).map_err(|e| e.to_string())) else {
            return;
        };
        use crate::pindai::{Foto, Kelompok, WajahFoto};
        let mut kelompok: Vec<Kelompok> = d.nama.iter().map(|n| Kelompok { cent: vec![1.0], anggota: vec![], nama: n.clone(), campur: false }).collect();
        let mut foto = vec![];
        for (fi, f) in d.foto.iter().enumerate() {
            let mut wajah = vec![];
            for (wi, x) in f.wajah.iter().enumerate() {
                kelompok[x.orang].anggota.push((fi, wi));
                wajah.push(WajahFoto { bbox: x.bbox, kel: Some(x.orang), sembunyi: false, patung: false });
            }
            foto.push(Foto { path: folder.join(&f.file), wajah });
        }
        self.album = Album { hasil: Hasil { foto, kelompok }, simpan: Simpanan { folder: Some(PathBuf::from(r"D:\Foto\Keluarga")), ..Default::default() } };
        for fi in 0..d.ditulis.min(self.album.hasil.foto.len()) {
            let n = self.album.nama_foto(fi);
            self.album.simpan.ditulis.insert(self.album.hasil.foto[fi].path.to_string_lossy().into(), n);
        }
        self.terapkan_hook();
        let v = |k: &str| std::env::var(k).ok().filter(|s| !s.is_empty());
        self.dipilih = true;
        self.demo = Some(Demo { shot: v("TW_SHOT").map(PathBuf::from), frame: 0 });
        self.versi += 1;
    }

    /// TW_HALAMAN=beranda|cari|detail, TW_CARI, TW_DETAIL, TW_LIHAT, TW_MENU, TW_SARING, TW_PROSES, TW_TOAST, TW_BENTUK=kotak|tinggi, TW_UKURAN=0|1|2,
    /// TW_DAFTAR=<nomor kelompok> + TW_KETIK: daftar nama di kartu terbuka.
    fn terapkan_hook(&mut self) {
        let v = |k: &str| std::env::var(k).ok().filter(|s| !s.is_empty());
        match v("TW_HALAMAN").as_deref() {
            Some("beranda") => self.album = Album { hasil: Hasil::default(), simpan: Simpanan::default() },
            Some("cari") => {
                self.halaman = Halaman::Cari;
                self.cari = v("TW_CARI").map(|s| s.split(',').map(str::to_string).collect()).unwrap_or_default();
            }
            Some("detail") => {
                self.versi += 1;
                let i: usize = v("TW_DETAIL").and_then(|s| s.parse().ok()).unwrap_or(0);
                let o = self.ringkas().orang.get(i).map(|o| o.siapa.clone());
                if let Some(s) = o {
                    self.buka_detail(s);
                }
            }
            _ => {}
        }
        if let Some(i) = v("TW_LIHAT").and_then(|s| s.parse().ok()) {
            self.lihat = Some(Lihat { daftar: (0..self.album.hasil.foto.len()).collect(), pos: i, menu: v("TW_MENU").and_then(|s| if s == "tambah" { Some(TANPA_WAJAH) } else { s.parse().ok() }), isian: String::new() });
        }
        if let Some(s) = v("TW_SARING") {
            self.saring = match s.as_str() {
                "1" => Saring::Belum,
                "3" => Saring::TanpaNama,
                "4" => Saring::Kabur,
                _ => Saring::Sudah,
            };
        }
        if let Some(n) = v("TW_PROSES").and_then(|s| s.parse().ok()) {
            self.proses = Some(Proses { judul: "Membaca wajah di foto…".into(), n, total: 1292, unduh: None, kelompok: None });
        }
        if let Some(t) = v("TW_BENTUK") {
            self.album.simpan.kartu_tinggi = t == "tinggi";
        }
        if let Some(u) = v("TW_UKURAN").and_then(|u| u.parse().ok()) {
            self.album.simpan.kartu_ukuran = u;
        }
        if let Some(k) = v("TW_DAFTAR").and_then(|s| s.parse().ok()) {
            self.daftar_nama = Some(k);
            self.isian.insert(k, v("TW_KETIK").unwrap_or_default());
        }
        if let Some(t) = v("TW_TOAST") {
            self.toast = Some((t, 0.0));
        }
    }

    fn langkah_demo(&mut self) {
        let sibuk = self.pemuat.sibuk();
        let Some(d) = &mut self.demo else { return };
        d.frame += 1;
        self.ctx.request_repaint();
        if self.proses.is_some() && std::env::var("TW_PROSES").is_err() {
            d.frame = 0;
            return;
        }
        if d.frame < 25 || (sibuk && d.frame < 600) {
            return;
        }
        let Some(file) = d.shot.take() else { return };
        let ctx = self.ctx.clone();
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
            let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            let _ = image::save_buffer(&file, &rgba, img.width() as u32, img.height() as u32, image::ColorType::Rgba8);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        })));
    }

    fn buka_detail(&mut self, s: Siapa) {
        self.isian_detail = match &s {
            Siapa::Nama(n) => n.clone(),
            Siapa::Kelompok(_) => String::new(),
        };
        self.kemiripan = self.cache.as_ref().map(|c| self.album.kemiripan_foto(&s, c)).unwrap_or_default();
        self.halaman = Halaman::Detail(s);
    }

    // ---------------- latar ----------------

    fn latar(&self, ui: &Ui, layar: Rect) {
        let p = ui.painter();
        p.rect_filled(layar, 0.0, LATAR);
        // gelembung lembut seperti gambar contoh
        for (x, y, r, a) in [(0.08, 0.12, 120.0, 22), (0.55, 0.05, 220.0, 16), (0.93, 0.85, 260.0, 18), (0.3, 0.97, 160.0, 14)] {
            p.circle_filled(pos2(layar.width() * x, layar.height() * y), r, Color32::from_white_alpha(a));
        }
        for (x, y, r) in [(0.27, 0.06, 7.0), (0.83, 0.03, 5.0), (0.985, 0.4, 6.0), (0.62, 0.985, 8.0), (0.02, 0.55, 5.0)] {
            p.circle_filled(pos2(layar.width() * x, layar.height() * y), r, Color32::from_white_alpha(120));
        }
    }

    // ---------------- beranda ----------------

    fn beranda(&mut self, ui: &mut Ui, kiri: Rect, kanan: Rect) {
        let p = ui.painter().clone();
        let x = kiri.left() + 56.0;
        let mut y = kiri.top() + 70.0;
        p.text(pos2(x, y), Align2::LEFT_TOP, "Kenali wajah,", huruf(46.0, 0), TEKS);
        y += 58.0;
        p.text(pos2(x, y), Align2::LEFT_TOP, "beri nama,", huruf(46.0, 2), MARUN);
        y += 58.0;
        p.text(pos2(x, y), Align2::LEFT_TOP, "temukan fotonya.", huruf(46.0, 0), TEKS);
        y += 92.0;
        for baris in [
            "Pilih folder foto. Aplikasi mencari wajah dan mengumpulkan",
            "wajah yang mirip. Kamu tinggal mengetik namanya, lalu nama itu",
            "ditulis ke kolom Tags di setiap foto.",
        ] {
            p.text(pos2(x, y), Align2::LEFT_TOP, baris, huruf(18.0, 0), TEKS2);
            y += 28.0;
        }
        y += 40.0;
        let mut r = Rect::from_min_size(pos2(x, y), vec2(340.0, 72.0));
        let terakhir = self.album.simpan.folder.as_ref().map(|f| f.display().to_string());
        if let Some(f) = &terakhir {
            if tombol_pil(ui, r, "Lanjutkan folder terakhir", Ikon::Panah, true, false).clicked() {
                self.lanjutkan();
            }
            let mut job = egui::text::LayoutJob::simple_singleline(f.clone(), huruf(15.0, 0), TEKS2);
            job.wrap = egui::text::TextWrapping::truncate_at_width(kiri.right() - x - 30.0);
            p.galley(pos2(x + 8.0, y + 84.0), p.layout_job(job), TEKS2);
            r = r.translate(vec2(356.0, 0.0)).with_max_x(x + 356.0 + 270.0);
            y += 28.0;
        }
        if tombol_pil(ui, r, if terakhir.is_some() { "Pilih folder lain" } else { "Pilih folder foto" }, Ikon::Panah, true, false).clicked() {
            self.pilih_folder();
        }
        y += 112.0;
        for (i, baris) in ["Foto tidak dipindah dan gambarnya tidak diubah.", "Semua berjalan di komputermu, foto tidak diunggah ke mana pun."].iter().enumerate() {
            let c = pos2(x + 9.0, y + 11.0 + i as f32 * 32.0);
            p.circle_filled(c, 9.0, PINK_TUA);
            ikon(&p, c, 9.0, Ikon::Centang, MARUN);
            p.text(c + vec2(22.0, 0.0), Align2::LEFT_CENTER, *baris, huruf(15.0, 0), TEKS2);
        }

        // panel kanan: cara kerja
        let p = ui.painter();
        p.text(kanan.left_top() + vec2(34.0, 40.0), Align2::LEFT_TOP, "Cara kerja", huruf(26.0, 1), TEKS);
        let panel = Rect::from_min_max(kanan.left_top() + vec2(0.0, 110.0), kanan.right_bottom());
        panel_tonjolan(p, panel, 34.0, 18.0, MARUN_TERANG, MARUN);
        let langkah = [
            ("Pilih folder foto", "Termasuk foto di dalam subfolder"),
            ("Beri nama wajah", "Ketik nama di kartu tiap orang"),
            ("Tulis ke tag foto", "Nama masuk ke Properties → Details → Tags"),
        ];
        for (i, (judul, ket)) in langkah.iter().enumerate() {
            let yy = panel.top() + 70.0 + i as f32 * 92.0;
            let c = pos2(panel.left() + 60.0, yy + 18.0);
            p.circle_filled(c, 27.0, Color32::from_white_alpha(28));
            p.circle_filled(c, 21.0, PEACH);
            p.text(c, Align2::CENTER_CENTER, (i + 1).to_string(), huruf(18.0, 2), MARUN);
            p.text(pos2(c.x + 44.0, yy + 4.0), Align2::LEFT_TOP, *judul, huruf(18.0, 1), Color32::WHITE);
            p.text(pos2(c.x + 44.0, yy + 30.0), Align2::LEFT_TOP, *ket, huruf(13.5, 0), PINK_TEKS);
        }
        let kotak = Rect::from_min_max(pos2(panel.left() + 26.0, panel.bottom() - 170.0), pos2(panel.right() - 26.0, panel.bottom() - 26.0));
        p.rect_filled(kotak, 28.0, PINK);
        p.text(kotak.left_top() + vec2(26.0, 26.0), Align2::LEFT_TOP, "Cari di File Explorer", huruf(15.0, 0), TEKS2);
        p.line_segment([kotak.left_top() + vec2(26.0, 58.0), kotak.right_top() + vec2(-26.0, 58.0)], Stroke::new(1.0, PINK_TUA));
        p.text(kotak.left_top() + vec2(26.0, 72.0), Align2::LEFT_TOP, "tag:Mama", huruf(30.0, 2), TEKS);
        p.text(kotak.left_top() + vec2(26.0, 112.0), Align2::LEFT_TOP, "semua foto yang ada Mama muncul", huruf(13.5, 0), TEKS2);
    }

    // ---------------- halaman orang ----------------

    /// Satu baris judul ramping: judul + folder di kiri, pilihan kartu dan tombol folder di kanan.
    fn kepala(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let x = r.left() + 40.0;
        let g1 = p.text(pos2(x, r.top() + 24.0), Align2::LEFT_TOP, "Kenali ", huruf(24.0, 0), TEKS);
        let g2 = p.text(g1.right_top(), Align2::LEFT_TOP, "wajahnya, ", huruf(24.0, 2), TEKS);
        p.text(g2.right_top(), Align2::LEFT_TOP, "tulis namanya", huruf(24.0, 0), TEKS);
        let folder = self.album.simpan.folder.as_ref().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let jumlah = format!("{}  ·  {} foto", folder, ribuan(self.album.hasil.foto.len()));
        let mut job = egui::text::LayoutJob::simple_singleline(jumlah, huruf(13.0, 0), TEKS2);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 340.0);
        p.galley(pos2(x, r.top() + 58.0), p.layout_job(job), TEKS2);
        // tombol ganti folder
        let c = pos2(r.right() - 60.0, r.top() + 48.0);
        let resp = ui.interact(Rect::from_center_size(c, vec2(50.0, 50.0)), Id::unique("ganti-folder"), Sense::click()).on_hover_text("Ganti folder foto");
        let h = ui.ctx().animate_bool(resp.id, resp.hovered());
        bayangan(&p, Rect::from_center_size(c, vec2(46.0, 46.0)), 23.0, 0.4 + h);
        p.circle_filled(c, 24.0, PEACH.lerp_to_gamma(PINK_TUA, h));
        ikon(&p, c, 18.0, Ikon::Folder, MARUN);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.pilih_folder();
        }
        // bentuk dan ukuran kartu
        let mut kanan = c.x - 44.0;
        let tombol = |ui: &mut Ui, kanan: &mut f32, nama: &str, pilih: bool, gambar: &dyn Fn(&egui::Painter, Pos2, Color32)| -> bool {
            let b = Rect::from_center_size(pos2(*kanan - 17.0, c.y), vec2(34.0, 34.0));
            *kanan -= 40.0;
            let t = ui.interact(b, Id::unique(("gaya", nama)), Sense::click()).on_hover_text(nama).on_hover_cursor(egui::CursorIcon::PointingHand);
            let h = ui.ctx().animate_bool(t.id, t.hovered());
            let p = ui.painter();
            p.rect_filled(b, 10.0, if pilih { PINK_TUA } else { KRIM.lerp_to_gamma(PINK, 0.5 + h * 0.5) });
            gambar(p, b.center(), if pilih { MARUN } else { TEKS2 });
            t.clicked()
        };
        let ukuran = self.album.simpan.kartu_ukuran;
        for (u, nama, sisi) in [(2u8, "Ukuran kecil", 8.0), (1, "Ukuran sedang", 12.0), (0, "Ukuran besar", 16.0)] {
            if tombol(ui, &mut kanan, nama, ukuran == u, &|p, c, w| {
                p.rect_filled(Rect::from_center_size(c, vec2(sisi, sisi)), 2.5, w);
            }) {
                self.album.simpan.kartu_ukuran = u;
                self.berubah();
            }
        }
        kanan -= 10.0;
        let tinggi = self.album.simpan.kartu_tinggi;
        for (t, nama, ukur) in [(true, "Kartu persegi panjang", vec2(11.0, 17.0)), (false, "Kartu kotak", vec2(15.0, 15.0))] {
            if tombol(ui, &mut kanan, nama, tinggi == t, &|p, c, w| {
                p.rect_stroke(Rect::from_center_size(c, ukur), 3.0, Stroke::new(2.0, w), egui::StrokeKind::Inside);
            }) {
                self.album.simpan.kartu_tinggi = t;
                self.berubah();
            }
        }
    }

    fn halaman_orang(&mut self, ui: &mut Ui, r: Rect) {
        self.kepala(ui, r);
        self.ringkas();
        let (belum, kabur, sudah, tanpa) = {
            let r = &self.ringkas.as_ref().unwrap().1;
            let b = r.orang.iter().filter(|o| matches!(o.siapa, Siapa::Kelompok(_))).count();
            let k = r.orang.iter().filter(|o| self.album.kurang_jelas(&o.siapa)).count();
            (b - k, k, r.orang.len() - b, r.tanpa_nama.len())
        };
        // pil saring
        let baris = Rect::from_min_size(pos2(r.left() + 40.0, r.top() + 90.0), vec2(r.width() - 80.0, 46.0));
        // jendela sempit: tulisan pil dipendekkan; kalau masih tidak muat, turun ke baris kedua
        let pendek = baris.width() < 1000.0;
        let bawah_pil = di(ui, baris, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(if pendek { 8.0 } else { 12.0 }, 8.0);
                for (s, teks, n) in [
                    (Saring::Semua, "Semua", belum + kabur + sudah),
                    (Saring::Belum, if pendek { "Belum" } else { "Belum bernama" }, belum),
                    (Saring::Kabur, "Kurang jelas", kabur),
                    (Saring::Sudah, if pendek { "Sudah" } else { "Sudah bernama" }, sudah),
                    (Saring::TanpaNama, if pendek { "Tanpa nama" } else { "Foto tanpa nama" }, tanpa),
                ] {
                    if pil(ui, teks, Some(n), self.halaman == Halaman::Orang && self.saring == s, false).clicked() {
                        self.saring = s;
                        self.halaman = Halaman::Orang;
                    }
                }
                let resp = pil(ui, "   Cari", None, false, false);
                ikon(ui.painter(), resp.rect.left_center() + vec2(22.0, 0.0), 15.0, Ikon::Cari, MARUN);
                if resp.clicked() {
                    self.halaman = Halaman::Cari;
                }
            })
            .response
            .rect
            .bottom()
        });
        let mut atas = bawah_pil + 14.0;
        let saring = self.saring;
        if saring == Saring::TanpaNama {
            ui.painter().text(pos2(r.left() + 40.0, atas + 8.0), Align2::LEFT_CENTER, "Ada orang terlewat? Buka fotonya, lalu klik Tambah nama.", huruf(14.0, 0), TEKS2);
            atas += 26.0;
        }
        let area = Rect::from_min_max(pos2(r.left() + 28.0, atas), pos2(r.right() - 10.0, r.bottom() - 12.0));
        if saring == Saring::TanpaNama {
            let foto = self.ringkas().tanpa_nama.clone();
            if foto.is_empty() {
                ui.painter().text(area.center_top() + vec2(0.0, 80.0), Align2::CENTER_CENTER, "Semua foto sudah ada namanya.", huruf(16.0, 0), TEKS2);
            } else {
                self.grid_foto(ui, area, &foto, None);
            }
            return;
        }
        let tampil: Vec<usize> = self.ringkas.as_ref().unwrap().1
            .orang
            .iter()
            .enumerate()
            .filter(|(_, o)| match saring {
                Saring::Semua => true,
                Saring::Belum => matches!(o.siapa, Siapa::Kelompok(_)) && !self.album.kurang_jelas(&o.siapa),
                Saring::Kabur => self.album.kurang_jelas(&o.siapa),
                Saring::Sudah => matches!(o.siapa, Siapa::Nama(_)),
                Saring::TanpaNama => false,
            })
            .map(|(i, _)| i)
            .collect();
        if tampil.is_empty() {
            let teks = if self.album.hasil.foto.is_empty() { "Belum ada foto di folder ini." } else { "Tidak ada orang di sini." };
            ui.painter().text(area.center_top() + vec2(0.0, 80.0), Align2::CENTER_CENTER, teks, huruf(16.0, 0), TEKS2);
            return;
        }
        let mut aksi: Option<(usize, AksiKartu)> = None;
        let (ukuran_kartu, kartu_tinggi) = (self.album.simpan.kartu_ukuran.min(2), self.album.simpan.kartu_tinggi);
        di(ui, area, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).id_salt("orang").show(ui, |ui| {
                let skala = SKALA_KARTU[ukuran_kartu as usize % 3];
                let jarak = if ukuran_kartu == 0 { 18.0 } else { 14.0 };
                let lebar_isi = ui.available_width() - 16.0;
                let kolom = ((lebar_isi + jarak) / (240.0 * skala + jarak)).floor().max(1.0) as usize;
                let lebar = (lebar_isi - jarak * (kolom - 1) as f32) / kolom as f32;
                let tinggi = if kartu_tinggi { lebar * 1.4 } else { lebar };
                ui.add_space(12.0);
                for baris in tampil.chunks(kolom) {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.spacing_mut().item_spacing.x = jarak;
                        for &i in baris {
                            if let Some(a) = self.kartu_orang(ui, i, vec2(lebar, tinggi), skala) {
                                aksi = Some((i, a));
                            }
                        }
                    });
                    ui.add_space(jarak);
                }
            });
        });
        if let Some((i, a)) = aksi {
            let siapa = self.ringkas().orang[i].siapa.clone();
            match (a, siapa) {
                (AksiKartu::Nama(n), Siapa::Kelompok(k)) => {
                    self.beri_nama_kartu(k, &n);
                    self.isian.remove(&k);
                    self.daftar_nama = None;
                    self.berubah();
                }
                (_, s) => self.buka_detail(s),
            }
        }
    }

    /// Kartu satu orang: foto wajah bulat, nama di bawahnya, lalu kolom nama.
    fn kartu_orang(&mut self, ui: &mut Ui, i: usize, ukuran: egui::Vec2, skala: f32) -> Option<AksiKartu> {
        let (r, resp) = ui.allocate_exact_size(ukuran, Sense::click());
        if !ui.is_rect_visible(r) {
            if hampir_terlihat(ui, r) {
                let w = self.ringkas().orang[i].wajah;
                self.pemuat.minta(kunci_kartu(w), &self.album, false);
            }
            return None;
        }
        let (siapa, wajah, jumlah) = {
            let o = &self.ringkas().orang[i];
            (o.siapa.clone(), o.wajah, o.foto.len())
        };
        let f = |x: f32| (x * skala).max(11.0);
        let id = Id::unique(("kartu", i));
        let isian_fokus = ui.ctx().memory(|m| m.focused()) == Some(id.with("isi"));
        let hover = ui.ctx().animate_bool(id, resp.hovered() || isian_fokus);
        let r = r.translate(vec2(0.0, -4.0 * hover));
        let p = ui.painter().clone();
        let sudut = 30.0 * skala;
        bayangan(&p, r, sudut, 0.35 + hover * 0.8);
        p.rect_filled(r, sudut, PINK.lerp_to_gamma(PINK_TUA, hover * 0.35));
        let m = (12.0 * skala).max(8.0);
        let tb = (48.0 * skala).max(32.0);
        let bawah = Rect::from_min_size(pos2(r.left() + m, r.bottom() - m - tb), vec2(r.width() - 2.0 * m, tb));
        // nama dan keterangan di atas baris bawah, foto bulat mengisi sisa ruang di atasnya
        let (judul, ket) = match &siapa {
            Siapa::Nama(n) => (n.clone(), format!("ada di {} foto", ribuan(jumlah))),
            Siapa::Kelompok(k) => {
                let ket = if self.album.hasil.kelompok[*k].campur {
                    format!("kurang jelas · {} foto", ribuan(jumlah))
                } else {
                    format!("ada di {} foto", ribuan(jumlah))
                };
                ("Siapa ini?".to_string(), ket)
            }
        };
        let lebar_teks = r.width() - 2.0 * m;
        let mut job = egui::text::LayoutJob::simple_singleline(judul, huruf(f(20.0), 2), TEKS);
        job.wrap = egui::text::TextWrapping::truncate_at_width(lebar_teks);
        let g = p.layout_job(job);
        let mut job = egui::text::LayoutJob::simple_singleline(ket, huruf(f(14.0), 0), TEKS2);
        job.wrap = egui::text::TextWrapping::truncate_at_width(lebar_teks);
        let g2 = p.layout_job(job);
        let y_ket = bawah.top() - m * 0.6 - g2.size().y;
        let y_judul = y_ket - g.size().y;
        p.galley(pos2(r.center().x - g.size().x / 2.0, y_judul), g, TEKS);
        p.galley(pos2(r.center().x - g2.size().x / 2.0, y_ket), g2, TEKS2);
        let atas = r.top() + m * 1.2;
        let bawah_foto = y_judul - m * 0.6;
        let rad = (((bawah_foto - atas) / 2.0).min(r.width() / 2.0 - m) - 4.0).max(10.0);
        let tex = self.pemuat.ambil(kunci_kartu(wajah), &self.album);
        wajah_bulat(ui, tex.as_ref(), pos2(r.center().x, (atas + bawah_foto) / 2.0), rad, Color32::WHITE);
        // baris bawah
        let mut hasil = None;
        p.rect_filled(bawah, tb / 2.0, Color32::WHITE);
        let rad_bulat = tb / 2.0 - 4.0;
        let bulat = pos2(bawah.right() - rad_bulat - 4.0, bawah.center().y);
        match &siapa {
            Siapa::Nama(n) => {
                let tunda = self.ringkas().tertunda_nama.get(n).copied().unwrap_or(0);
                let (teks, warna) = if tunda > 0 { (format!("{} belum ditag", ribuan(tunda)), MARUN) } else { ("tag sudah ditulis".to_string(), TEKS2) };
                let mut job = egui::text::LayoutJob::simple_singleline(teks, huruf(f(13.5), 1), warna);
                job.wrap = egui::text::TextWrapping::truncate_at_width(bawah.width() - rad_bulat * 2.0 - 24.0);
                let g = p.layout_job(job);
                p.galley(pos2(bawah.left() + f(18.0).min(tb / 2.0), bawah.center().y - g.size().y / 2.0), g, warna);
                p.circle_filled(bulat, rad_bulat, MARUN);
                ikon(&p, bulat, rad_bulat * 0.65, Ikon::Kanan, Color32::WHITE);
            }
            Siapa::Kelompok(k) => {
                let isian = self.isian.entry(*k).or_default();
                let kiri = f(16.0).min(tb / 2.0);
                let kotak = Rect::from_min_max(pos2(bawah.left() + kiri, bawah.center().y - f(10.0)), pos2(bulat.x - rad_bulat - 6.0, bawah.center().y + f(10.0)));
                let te = taruh(
                    ui,
                    kotak,
                    TextEdit::singleline(isian).id(id.with("isi")).hint_text("Ketik nama…").frame(egui::Frame::NONE).font(huruf(f(15.0), 0)).text_color(TEKS).margin(egui::Margin::ZERO),
                );
                let enter = te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let tombol = ui.interact(Rect::from_center_size(bulat, egui::Vec2::splat(rad_bulat * 2.0)), id.with("ok"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let ada = !isian.trim().is_empty();
                p.circle_filled(bulat, rad_bulat, if ada { MARUN } else { PINK_TUA });
                ikon(&p, bulat, rad_bulat * 0.7, Ikon::Centang, if ada { PEACH } else { Color32::WHITE });
                if (enter || tombol.clicked()) && ada {
                    hasil = Some(AksiKartu::Nama(isian.clone()));
                }
                // daftar nama yang sudah pernah dipakai, tersaring sesuai huruf yang diketik
                if te.has_focus() {
                    self.daftar_nama = Some(*k);
                }
                if self.daftar_nama == Some(*k) && hasil.is_none() {
                    let cari = isian.trim().to_lowercase();
                    let cocok: Vec<String> = self.album.semua_nama().into_iter().filter(|n| n.to_lowercase().contains(&cari)).collect();
                    let mut daerah = Rect::NOTHING;
                    if !cocok.is_empty() {
                        let lebar = bawah.width().max(260.0);
                        let a = egui::Area::new(id.with("daftar")).order(egui::Order::Foreground).fixed_pos(pos2(bawah.left(), bawah.bottom() + 8.0)).show(ui.ctx(), |ui| {
                            egui::Frame::new().fill(KARTU).corner_radius(22).inner_margin(14).shadow(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(90) }).show(ui, |ui| {
                                ui.set_width(lebar - 28.0);
                                ui.label(egui::RichText::new("Pilih nama").font(huruf(13.0, 1)).color(TEKS2));
                                ui.add_space(4.0);
                                egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                                        for n in &cocok {
                                            if pil(ui, n, None, false, true).clicked() {
                                                hasil = Some(AksiKartu::Nama(n.clone()));
                                            }
                                        }
                                    });
                                });
                            });
                        });
                        daerah = a.response.rect;
                    }
                    let luar = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !kotak.contains(q) && !daerah.contains(q)));
                    if hasil.is_some() || luar || ui.input(|i| i.key_pressed(Key::Escape)) {
                        self.daftar_nama = None;
                    }
                }
            }
        }
        if hasil.is_none() && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            hasil = Some(AksiKartu::Buka);
        }
        hasil
    }

    // ---------------- halaman detail satu orang ----------------

    fn tombol_kembali(&mut self, ui: &mut Ui, c: Pos2) -> bool {
        let resp = ui.interact(Rect::from_center_size(c, vec2(48.0, 48.0)), Id::unique("kembali"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = ui.ctx().animate_bool(resp.id, resp.hovered());
        let p = ui.painter();
        p.circle_filled(c, 24.0, KRIM.lerp_to_gamma(PINK, h));
        p.circle_stroke(c, 24.0, Stroke::new(1.0, PINK_TUA));
        ikon(p, c, 16.0, Ikon::Kembali, TEKS);
        resp.clicked() || ui.input(|i| i.key_pressed(Key::Escape)) && self.lihat.is_none()
    }

    fn halaman_detail(&mut self, ui: &mut Ui, r: Rect, siapa: Siapa) {
        let Some(o) = self.ringkas().orang.iter().find(|o| o.siapa == siapa).map(|o| (o.wajah, o.foto.clone())) else {
            self.halaman = Halaman::Orang;
            return;
        };
        let (wajah, mut foto) = o;
        // paling meragukan di atas; foto yang dipastikan sendiri di bawah
        let nilai = |fi: &usize| self.kemiripan.get(fi).copied().unwrap_or(f32::INFINITY);
        foto.sort_by(|a, b| nilai(a).total_cmp(&nilai(b)));
        // satu baris: kembali, wajah, isian nama, simpan, hapus nama
        let y = r.top() + 54.0;
        if self.tombol_kembali(ui, pos2(r.left() + 64.0, y)) {
            self.halaman = Halaman::Orang;
            return;
        }
        let p = ui.painter().clone();
        let tex = self.pemuat.ambil(kunci_kartu(wajah), &self.album);
        wajah_bulat(ui, tex.as_ref(), pos2(r.left() + 128.0, y), 26.0, PINK_TUA);
        let bernama = matches!(siapa, Siapa::Nama(_));
        let hapus_r = Rect::from_min_size(pos2(r.right() - 40.0 - 116.0, y - 17.0), vec2(116.0, 34.0));
        let kanan = if bernama { hapus_r.left() - 14.0 } else { r.right() - 40.0 };
        let tombol = Rect::from_min_size(pos2(kanan - 210.0, y - 26.0), vec2(210.0, 52.0));
        let isian_r = Rect::from_min_max(pos2(r.left() + 170.0, y - 24.0), pos2(tombol.left() - 12.0, y + 24.0));
        p.rect_filled(isian_r, 24.0, PINK);
        let te = taruh(
            ui,
            isian_r.shrink2(vec2(22.0, 13.0)),
            TextEdit::singleline(&mut self.isian_detail).id(Id::unique("isi-detail")).hint_text("Siapa ini? Ketik nama…").frame(egui::Frame::NONE).font(huruf(17.0, 0)).text_color(TEKS).margin(egui::Margin::ZERO),
        );
        let enter = te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let label = if bernama { "Simpan nama" } else { "Beri nama" };
        let ada = !self.isian_detail.trim().is_empty();
        let simpan = tombol_pil(ui, tombol, label, Ikon::Centang, ada, false).clicked() || enter && ada;
        if let Siapa::Nama(n) = &siapa {
            let hr = ui.interact(hapus_r, Id::unique("hapus-nama"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let hh = ui.ctx().animate_bool(hr.id, hr.hovered());
            p.rect_filled(hapus_r, 17.0, PINK.lerp_to_gamma(PINK_TUA, hh));
            p.text(hapus_r.center(), Align2::CENTER_CENTER, "Hapus nama", huruf(13.5, 1), MARUN);
            if hr.on_hover_text("Wajah ini jadi belum bernama lagi").clicked() {
                self.album.ganti_nama(n, None);
                self.berubah();
                self.halaman = Halaman::Orang;
                return;
            }
        }
        if simpan {
            let baru = self.isian_detail.clone();
            match &siapa {
                Siapa::Kelompok(k) => self.beri_nama_kartu(*k, &baru),
                Siapa::Nama(n) => self.album.ganti_nama(n, Some(&baru)),
            }
            self.berubah();
            if let Some(n) = crate::logika::rapikan_nama(&baru) {
                self.buka_detail(Siapa::Nama(n));
            }
            return;
        }

        // daftar foto
        let y = r.top() + 104.0;
        p.text(pos2(r.left() + 40.0, y), Align2::LEFT_CENTER, format!("{} foto, yang paling meragukan di atas", ribuan(foto.len())), huruf(15.0, 1), TEKS);
        p.text(pos2(r.right() - 40.0, y), Align2::RIGHT_CENTER, "Salah orang? Klik  Bukan dia", huruf(14.0, 0), PUCAT);
        let area = Rect::from_min_max(pos2(r.left() + 28.0, y + 12.0), pos2(r.right() - 16.0, r.bottom() - 12.0));
        if let Some(fi) = self.grid_foto(ui, area, &foto, Some(&siapa)) {
            self.album.keluarkan(&siapa, fi);
            self.berubah();
        }
    }

    /// Kisi foto. Klik = buka penampil. Kalau `siapa` diisi, tiap foto punya tombol "Bukan dia"; hasilnya foto yang diklik.
    fn grid_foto(&mut self, ui: &mut Ui, area: Rect, foto: &[usize], siapa: Option<&Siapa>) -> Option<usize> {
        let mut bukan = None;
        let mut buka = None;
        di(ui, area, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).id_salt(("grid", siapa.is_some())).show(ui, |ui| {
                let jarak = 14.0;
                let lebar_isi = ui.available_width() - 14.0;
                let kolom = ((lebar_isi + jarak) / (150.0 + jarak)).floor().max(1.0) as usize;
                let lebar = (lebar_isi - jarak * (kolom - 1) as f32) / kolom as f32;
                ui.add_space(12.0);
                for baris in foto.chunks(kolom) {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.spacing_mut().item_spacing.x = jarak;
                        for &fi in baris {
                            let (r, resp) = ui.allocate_exact_size(vec2(lebar, lebar), Sense::click());
                            if !ui.is_rect_visible(r) {
                                if hampir_terlihat(ui, r) {
                                    self.pemuat.minta(Kunci::Kotak(fi), &self.album, false);
                                }
                                continue;
                            }
                            let h = ui.ctx().animate_bool(Id::unique(("foto", fi)), ui.rect_contains_pointer(r));
                            let p = ui.painter();
                            bayangan(p, r, 22.0, 0.2 + h * 0.7);
                            match self.pemuat.ambil(Kunci::Kotak(fi), &self.album) {
                                Some(t) => {
                                    egui::Image::new((t.id(), r.size())).corner_radius(22).paint_at(ui, r);
                                }
                                None => {
                                    p.rect_filled(r, 22.0, PINK);
                                }
                            }
                            let mut kena_bukan = false;
                            if siapa.is_some() && h > 0.05 {
                                let b = Rect::from_min_size(pos2(r.left() + 10.0, r.bottom() - 44.0), vec2(r.width() - 20.0, 34.0));
                                let br = ui.interact(b, Id::unique(("bukan", fi)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                                let bh = ui.ctx().animate_bool(br.id, br.hovered());
                                let p = ui.painter();
                                p.rect_filled(b, 17.0, MARUN.lerp_to_gamma(MARUN_TERANG, bh).gamma_multiply(h));
                                ikon(p, b.left_center() + vec2(18.0, 0.0), 10.0, Ikon::Silang, PEACH.gamma_multiply(h));
                                p.text(b.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, "Bukan dia", huruf(13.5, 1), Color32::WHITE.gamma_multiply(h));
                                if br.clicked() {
                                    bukan = Some(fi);
                                    kena_bukan = true;
                                }
                            }
                            if !kena_bukan && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                buka = Some(fi);
                            }
                        }
                    });
                    ui.add_space(jarak);
                }
            });
        });
        if let Some(fi) = buka {
            let pos = foto.iter().position(|&x| x == fi).unwrap_or(0);
            self.lihat = Some(Lihat { daftar: foto.to_vec(), pos, menu: None, isian: String::new() });
        }
        bukan
    }

    // ---------------- halaman cari ----------------

    fn halaman_cari(&mut self, ui: &mut Ui, r: Rect) {
        if self.tombol_kembali(ui, r.left_top() + vec2(64.0, 58.0)) {
            self.halaman = Halaman::Orang;
            return;
        }
        let p = ui.painter().clone();
        p.text(pos2(r.center().x, r.top() + 58.0), Align2::CENTER_CENTER, "Cari foto", huruf(26.0, 1), TEKS);
        p.text(pos2(r.left() + 40.0, r.top() + 112.0), Align2::LEFT_TOP, "Pilih satu orang atau lebih. Yang muncul hanya foto yang ada mereka semua.", huruf(15.0, 0), TEKS2);
        let nama = self.album.semua_nama();
        if nama.is_empty() {
            p.text(r.center(), Align2::CENTER_CENTER, "Belum ada nama. Beri nama wajah dulu di halaman depan.", huruf(16.0, 0), TEKS2);
            return;
        }
        let pilihan = Rect::from_min_max(pos2(r.left() + 40.0, r.top() + 146.0), pos2(r.right() - 40.0, r.top() + 300.0));
        let mut tinggi = 0.0;
        di(ui, pilihan, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                for n in &nama {
                    let dipilih = self.cari.contains(n);
                    if pil(ui, n, None, dipilih, true).clicked() {
                        if dipilih {
                            self.cari.remove(n);
                        } else {
                            self.cari.insert(n.clone());
                        }
                    }
                }
            });
            tinggi = ui.min_rect().height();
        });
        let foto: Vec<usize> = if self.cari.is_empty() {
            vec![]
        } else {
            (0..self.album.hasil.foto.len())
                .filter(|&fi| {
                    let n = self.album.nama_foto(fi);
                    self.cari.iter().all(|c| n.contains(c))
                })
                .collect()
        };
        let y = pilihan.top() + tinggi + 34.0;
        let p = ui.painter();
        if self.cari.is_empty() {
            p.text(pos2(r.left() + 40.0, y), Align2::LEFT_CENTER, "Belum ada orang yang dipilih.", huruf(16.0, 0), PUCAT);
            return;
        }
        let nama_pilih: Vec<&str> = self.cari.iter().map(String::as_str).collect();
        let teks = match nama_pilih.len() {
            1 => nama_pilih[0].to_string(),
            _ => format!("{} dan {}", nama_pilih[..nama_pilih.len() - 1].join(", "), nama_pilih[nama_pilih.len() - 1]),
        };
        let g = p.text(pos2(r.left() + 40.0, y), Align2::LEFT_CENTER, format!("{} foto ", ribuan(foto.len())), huruf(22.0, 2), TEKS);
        p.text(g.right_center(), Align2::LEFT_CENTER, format!("bersama {teks}"), huruf(17.0, 0), TEKS2);
        let area = Rect::from_min_max(pos2(r.left() + 28.0, y + 22.0), pos2(r.right() - 16.0, r.bottom() - 12.0));
        self.grid_foto(ui, area, &foto, None);
    }

    // ---------------- panel kanan: siap ditulis ----------------

    fn panel_tulis(&mut self, ui: &mut Ui, r: Rect) {
        let (bernama, tertunda, baris): (usize, usize, Vec<(String, (usize, usize), usize, usize)>) = {
            let rk = self.ringkas();
            let baris = rk
                .orang
                .iter()
                .filter_map(|o| match &o.siapa {
                    Siapa::Nama(n) => Some((n.clone(), o.wajah, o.foto.len(), rk.tertunda_nama.get(n).copied().unwrap_or(0))),
                    _ => None,
                })
                .collect();
            (rk.bernama, rk.tertunda, baris)
        };
        let p = ui.painter().clone();
        p.text(r.left_top() + vec2(34.0, 40.0), Align2::LEFT_TOP, "Siap ditulis", huruf(26.0, 1), TEKS);
        let c = pos2(r.right() - 50.0, r.top() + 58.0);
        p.circle_filled(c, 22.0, PEACH);
        p.text(c, Align2::CENTER_CENTER, baris.len().to_string(), huruf(17.0, 2), MARUN);
        let panel = Rect::from_min_max(r.left_top() + vec2(0.0, 110.0), r.right_bottom());
        panel_tonjolan(&p, panel, 34.0, 18.0, MARUN_TERANG, MARUN);

        let tinggi_bawah = 270.0;
        let daftar = Rect::from_min_max(panel.left_top() + vec2(18.0, 40.0), pos2(panel.right() - 10.0, panel.bottom() - tinggi_bawah));
        if baris.is_empty() {
            p.text(daftar.center_top() + vec2(0.0, 30.0), Align2::CENTER_TOP, "Belum ada yang diberi nama.", huruf(16.0, 1), Color32::WHITE);
            p.text(daftar.center_top() + vec2(0.0, 58.0), Align2::CENTER_TOP, "Ketik nama di kartu wajah sebelah kiri.", huruf(14.0, 0), PINK_TEKS);
        }
        let mut buka = None;
        di(ui, daftar, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).id_salt("siap").show(ui, |ui| {
                for (n, wajah, jumlah, tunda) in &baris {
                    let (rr, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 10.0, 74.0), Sense::click());
                    if !ui.is_rect_visible(rr) {
                        continue;
                    }
                    let h = ui.ctx().animate_bool(resp.id, resp.hovered());
                    let p = ui.painter();
                    p.rect_filled(rr, 20.0, Color32::from_white_alpha((14.0 * h) as u8));
                    let c = pos2(rr.left() + 40.0, rr.center().y);
                    p.circle_filled(c, 29.0, Color32::from_white_alpha(30));
                    let tex = self.pemuat.ambil(kunci_kartu(*wajah), &self.album);
                    wajah_bulat(ui, tex.as_ref(), c, 23.0, PINK_TUA);
                    let p = ui.painter();
                    let mut job = egui::text::LayoutJob::simple_singleline(n.clone(), huruf(16.5, 1), Color32::WHITE);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(rr.width() - 200.0);
                    p.galley(pos2(c.x + 42.0, rr.center().y - 22.0), p.layout_job(job), Color32::WHITE);
                    p.text(pos2(c.x + 42.0, rr.center().y + 4.0), Align2::LEFT_TOP, format!("ada di {} foto", ribuan(*jumlah)), huruf(13.0, 0), PINK_TEKS);
                    let (teks, isi, warna) = if *tunda > 0 { (format!("+{}", ribuan(*tunda)), Color32::WHITE, MARUN) } else { ("sudah".into(), Color32::from_white_alpha(30), PINK_TEKS) };
                    let lebar = 18.0 + 8.5 * teks.len() as f32;
                    let pr = Rect::from_center_size(pos2(rr.right() - 14.0 - lebar / 2.0, rr.center().y), vec2(lebar, 30.0));
                    p.rect_filled(pr, 15.0, isi);
                    p.text(pr.center(), Align2::CENTER_CENTER, teks, huruf(14.0, 2), warna);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        buka = Some(n.clone());
                    }
                }
            });
        });
        if let Some(n) = buka {
            self.buka_detail(Siapa::Nama(n));
        }

        // kotak ringkasan (seperti "Total Amount")
        let p = ui.painter().clone();
        let kotak = Rect::from_min_max(pos2(panel.left() + 22.0, panel.bottom() - tinggi_bawah + 14.0), pos2(panel.right() - 22.0, panel.bottom() - 112.0));
        p.rect_filled(kotak, 28.0, PINK);
        p.text(kotak.left_top() + vec2(24.0, 22.0), Align2::LEFT_TOP, "Foto yang ada namanya", huruf(14.5, 0), TEKS2);
        p.text(kotak.right_top() + vec2(-24.0, 22.0), Align2::RIGHT_TOP, ribuan(bernama), huruf(15.0, 2), TEKS);
        p.line_segment([kotak.left_top() + vec2(24.0, 52.0), kotak.right_top() + vec2(-24.0, 52.0)], Stroke::new(1.0, PINK_TUA));
        let label = p.text(kotak.left_top() + vec2(24.0, 64.0), Align2::LEFT_TOP, "Belum ditulis ke tag", huruf(14.5, 0), TEKS2);
        let tanpa_kolom = self.ringkas().tanpa_kolom;
        if tanpa_kolom > 0 {
            let r = p.text(pos2(label.right() + 8.0, label.top() + 2.0), Align2::LEFT_TOP, format!("+{} tanpa kolom tag", ribuan(tanpa_kolom)), huruf(12.5, 0), PUCAT);
            ui.interact(r, ui.scope_id().with("tanpa_kolom"), Sense::hover())
                .on_hover_text("Foto WebP, BMP, dan GIF tidak punya kolom Tags di Windows.\nNamanya tetap tersimpan dan bisa dicari di aplikasi ini.");
        }
        p.text(kotak.left_top() + vec2(24.0, 86.0), Align2::LEFT_TOP, format!("{} foto", ribuan(tertunda)), huruf(30.0, 2), TEKS);
        // tumpukan wajah kecil di kanan (pengganti gambar es krim)
        for (k, (_, wajah, _, _)) in baris.iter().take(3).enumerate().collect::<Vec<_>>().into_iter().rev() {
            let c = pos2(kotak.right() - 46.0 - k as f32 * 30.0, kotak.bottom() - 36.0);
            let tex = self.pemuat.ambil(kunci_kartu(*wajah), &self.album);
            wajah_bulat(ui, tex.as_ref(), c, 22.0, PINK);
        }

        let tombol = Rect::from_min_max(pos2(panel.left() + 22.0, panel.bottom() - 90.0), pos2(panel.right() - 22.0, panel.bottom() - 22.0));
        let teks = if tertunda > 0 { "Tulis ke tag foto" } else { "Semua tag sudah ditulis" };
        if tombol_pil(ui, tombol, teks, Ikon::Tiga, tertunda > 0 && self.proses.is_none(), true).clicked() {
            self.mulai_tulis();
        }
    }

    // ---------------- penampil foto ----------------

    fn penampil(&mut self, ctx: &egui::Context) {
        let Some(l) = &mut self.lihat else { return };
        let layar = ctx.content_rect();
        let mut tutup = ctx.input(|i| i.key_pressed(Key::Escape)) && l.menu.is_none();
        if l.menu.is_none() {
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) && l.pos + 1 < l.daftar.len() {
                l.pos += 1;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) && l.pos > 0 {
                l.pos -= 1;
            }
        } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
            l.menu = None;
        }
        let fi = l.daftar[l.pos];
        let mut koreksi: Option<(usize, Option<String>)> = None;
        egui::Area::new(Id::unique("penampil")).order(egui::Order::Foreground).fixed_pos(layar.min).show(ctx, |ui| {
            ui.set_min_size(layar.size());
            let latar = ui.interact(layar, Id::unique("penampil-latar"), Sense::click());
            let p = ui.painter().clone();
            p.rect_filled(layar, 0.0, Color32::from_rgba_unmultiplied(40, 6, 22, 235));
            let area = Rect::from_min_max(layar.min + vec2(90.0, 70.0), layar.max - vec2(90.0, 96.0));
            let tex = self.pemuat.ambil(Kunci::Penuh(fi), &self.album).or_else(|| self.pemuat.ambil(Kunci::Kotak(fi), &self.album));
            let l = self.lihat.as_mut().unwrap();
            let Some(t) = tex else {
                p.text(area.center(), Align2::CENTER_CENTER, "Membuka foto…", huruf(16.0, 0), PINK_TEKS);
                return;
            };
            let ukuran = t.resolution_vec2();
            let skala = (area.width() / ukuran.x).min(area.height() / ukuran.y);
            let gr = Rect::from_center_size(area.center(), ukuran * skala);
            let penuh = self.pemuat.tex.get(&Kunci::Penuh(fi)).is_some();
            egui::Image::new((t.id(), gr.size())).corner_radius(18).paint_at(ui, gr);
            // kotak wajah dan nama (hanya kalau gambar penuh sudah siap, karena koordinatnya ikut gambar itu)
            let foto = &self.album.hasil.foto[fi];
            if penuh {
                for (wi, wj) in foto.wajah.iter().enumerate() {
                    let nama = self.album.nama_wajah(fi, wi);
                    if (wj.kel.is_none() || wj.sembunyi) && nama.is_none() {
                        continue;
                    }
                    let b = wj.bbox;
                    let kr = Rect::from_min_max(gr.min + vec2(b[0], b[1]) * skala, gr.min + vec2(b[2], b[3]) * skala);
                    let warna = if nama.is_some() { PEACH } else { Color32::WHITE };
                    p.rect_stroke(kr, 10.0, Stroke::new(2.5, warna), StrokeKind::Outside);
                    let teks = nama.clone().unwrap_or_else(|| "Siapa?".into());
                    let lebar = p.layout_no_wrap(teks.clone(), huruf(14.0, 1), TEKS).size().x + 26.0;
                    // label di bawah kotak, tapi tetap di dalam foto
                    let lr = Rect::from_center_size(pos2(kr.center().x, (kr.bottom() + 22.0).min(gr.bottom() - 24.0)), vec2(lebar, 30.0));
                    let resp = ui.interact(lr, Id::unique(("label", wi)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let h = ui.ctx().animate_bool(resp.id, resp.hovered() || l.menu == Some(wi));
                    p.rect_filled(lr, 15.0, warna.lerp_to_gamma(PINK_TUA, h * 0.5));
                    p.text(lr.center(), Align2::CENTER_CENTER, teks, huruf(14.0, 1), MARUN);
                    if resp.clicked() {
                        l.menu = if l.menu == Some(wi) { None } else { Some(wi) };
                        l.isian.clear();
                    }
                }
            }
            // keterangan bawah
            let nama = self.album.nama_foto(fi);
            let ket = if nama.is_empty() { "Belum ada nama di foto ini".to_string() } else { nama.join(", ") };
            p.text(pos2(layar.center().x, layar.bottom() - 58.0), Align2::CENTER_CENTER, ket, huruf(17.0, 1), Color32::WHITE);
            p.text(
                pos2(layar.center().x, layar.bottom() - 32.0),
                Align2::CENTER_CENTER,
                format!("{}  ·  {} dari {}  ·  klik label nama untuk membetulkan", foto.path.file_name().unwrap_or_default().to_string_lossy(), l.pos + 1, l.daftar.len()),
                huruf(13.0, 0),
                PINK_TEKS,
            );
            // tombol tutup, kiri, kanan
            let tombol = |ui: &mut Ui, c: Pos2, jenis: Ikon, id: &str, aktif: bool| -> bool {
                let r = ui.interact(Rect::from_center_size(c, vec2(52.0, 52.0)), Id::unique(id), if aktif { Sense::click() } else { Sense::hover() });
                let h = ui.ctx().animate_bool(r.id, r.hovered() && aktif);
                let p = ui.painter();
                p.circle_filled(c, 26.0, Color32::from_white_alpha(if aktif { (26.0 + 40.0 * h) as u8 } else { 8 }));
                ikon(p, c, 17.0, jenis, if aktif { Color32::WHITE } else { Color32::from_white_alpha(50) });
                aktif && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
            };
            if tombol(ui, layar.right_top() + vec2(-48.0, 44.0), Ikon::Silang, "tutup", true) {
                tutup = true;
            }
            if tombol(ui, pos2(layar.left() + 44.0, layar.center().y), Ikon::Kiri, "kiri", l.pos > 0) {
                l.pos -= 1;
                l.menu = None;
            }
            if tombol(ui, pos2(layar.right() - 44.0, layar.center().y), Ikon::Kanan, "kanan", l.pos + 1 < l.daftar.len()) {
                l.pos += 1;
                l.menu = None;
            }
            // tombol tambah nama: untuk orang yang tidak terdeteksi sama sekali
            let tambah = Rect::from_min_size(pos2(layar.right() - 236.0, layar.bottom() - 70.0), vec2(200.0, 46.0));
            let tr = ui.interact(tambah, Id::unique("tambah-nama"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let th = ui.ctx().animate_bool(tr.id, tr.hovered() || l.menu == Some(TANPA_WAJAH));
            p.rect_filled(tambah, 23.0, PEACH.lerp_to_gamma(Color32::WHITE, th * 0.4));
            p.text(tambah.center(), Align2::CENTER_CENTER, "+  Tambah nama", huruf(15.0, 1), MARUN);
            if tr.on_hover_text("Untuk orang di foto ini yang tidak ada kotaknya").clicked() {
                l.menu = if l.menu == Some(TANPA_WAJAH) { None } else { Some(TANPA_WAJAH) };
                l.isian.clear();
            }
            // menu koreksi satu wajah, atau tambah nama ke seluruh foto
            let menu = l.menu.and_then(|wi| {
                if wi == TANPA_WAJAH {
                    return Some((wi, pos2(tambah.right() - 300.0, tambah.top() - 340.0)));
                }
                let b = foto.wajah.get(wi).filter(|_| penuh)?.bbox;
                let bawah = gr.min + vec2((b[0] + b[2]) / 2.0, b[3]) * skala + vec2(0.0, 44.0);
                Some((wi, pos2((bawah.x - 150.0).clamp(layar.left() + 10.0, layar.right() - 310.0), bawah.y.min(layar.bottom() - 330.0))))
            });
            if let Some((wi, pos)) = menu {
                let semua = self.album.semua_nama();
                let manual = wi == TANPA_WAJAH;
                let terpilih: Vec<String> = if manual { self.album.nama_manual(fi).to_vec() } else { self.album.nama_wajah(fi, wi).into_iter().collect() };
                let sekarang = (!manual).then(|| terpilih.first().cloned()).flatten();
                let lebar = 300.0;
                egui::Area::new(Id::unique("menu-wajah")).order(egui::Order::Tooltip).fixed_pos(pos).show(ui.ctx(), |ui| {
                    egui::Frame::new().fill(KARTU).corner_radius(24).inner_margin(18).shadow(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(90) }).show(ui, |ui| {
                        ui.set_width(lebar - 36.0);
                        ui.label(egui::RichText::new(if manual { "Siapa lagi di foto ini?" } else { "Ini siapa?" }).font(huruf(17.0, 1)).color(TEKS));
                        if manual {
                            ui.label(egui::RichText::new("Nama yang dipilih ditambahkan ke foto ini. Klik lagi untuk menghapus.").font(huruf(12.5, 0)).color(TEKS2));
                        }
                        ui.add_space(6.0);
                        let ir = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover()).0;
                        ui.painter().rect_filled(ir, 22.0, Color32::WHITE);
                        ui.painter().rect_stroke(ir, 22.0, Stroke::new(1.0, PINK_TUA), StrokeKind::Inside);
                        let te = taruh(ui, 
                            ir.shrink2(vec2(18.0, 12.0)),
                            TextEdit::singleline(&mut l.isian).id(Id::unique("isi-menu")).hint_text("Ketik nama baru…").frame(egui::Frame::NONE).font(huruf(15.0, 0)).text_color(TEKS).margin(egui::Margin::ZERO),
                        );
                        te.request_focus();
                        if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !l.isian.trim().is_empty() {
                            koreksi = Some((wi, Some(l.isian.clone())));
                        }
                        ui.add_space(8.0);
                        let cari = l.isian.trim().to_lowercase();
                        egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                                for n in semua.iter().filter(|n| cari.is_empty() || n.to_lowercase().contains(&cari)) {
                                    if pil(ui, n, None, terpilih.contains(n), true).clicked() {
                                        koreksi = Some((wi, Some(n.clone())));
                                    }
                                }
                            });
                        });
                        if sekarang.is_some() {
                            ui.add_space(8.0);
                            if pil(ui, "Bukan siapa-siapa", None, false, false).on_hover_text("Hapus nama dari wajah ini").clicked() {
                                koreksi = Some((wi, None));
                            }
                        }
                    });
                });
            }
            if latar.clicked() {
                if l.menu.is_some() {
                    l.menu = None;
                } else {
                    tutup = true;
                }
            }
        });
        if let Some((wi, nama)) = koreksi {
            if wi == TANPA_WAJAH {
                if let Some(n) = &nama {
                    self.album.ubah_manual(fi, n);
                }
                if let Some(l) = &mut self.lihat {
                    l.isian.clear();
                }
            } else {
                match &nama {
                    Some(n) => self.album.beri_nama_wajah(fi, wi, n),
                    None => self.album.koreksi(fi, wi, None),
                }
                if let Some(l) = &mut self.lihat {
                    l.menu = None;
                }
            }
            self.berubah();
        }
        if tutup {
            self.lihat = None;
        }
    }

    // ---------------- lapisan proses dan pesan ----------------

    fn lapisan_proses(&self, ctx: &egui::Context) {
        let Some(pr) = &self.proses else { return };
        let layar = ctx.content_rect();
        egui::Area::new(Id::unique("proses")).order(egui::Order::Foreground).fixed_pos(layar.min).show(ctx, |ui| {
            ui.set_min_size(layar.size());
            ui.interact(layar, Id::unique("proses-latar"), Sense::click_and_drag());
            let p = ui.painter();
            p.rect_filled(layar, 0.0, Color32::from_rgba_unmultiplied(236, 223, 221, 200));
            let kartu = Rect::from_center_size(layar.center(), vec2(460.0, 230.0));
            bayangan(p, kartu, 34.0, 1.6);
            panel_tonjolan(p, kartu, 34.0, 16.0, MARUN_TERANG, MARUN);
            p.text(kartu.left_top() + vec2(38.0, 52.0), Align2::LEFT_TOP, &pr.judul, huruf(22.0, 1), Color32::WHITE);
            let (teks, frac) = match pr.unduh {
                Some((a, b)) => (
                    format!("Sekali saja, {} dari {} MB", a / 1_000_000, if b > 0 { (b / 1_000_000).to_string() } else { "?".into() }),
                    if b > 0 { a as f32 / b as f32 } else { 0.0 },
                ),
                None if pr.kelompok.is_some() => (format!("{} foto sudah dipindai", ribuan(pr.total)), pr.kelompok.unwrap()),
                None if pr.total > 0 => (format!("{} dari {} foto", ribuan(pr.n), ribuan(pr.total)), pr.n as f32 / pr.total as f32),
                None => ("Menyiapkan pengenal wajah".into(), -1.0),
            };
            p.text(kartu.left_top() + vec2(38.0, 92.0), Align2::LEFT_TOP, teks, huruf(15.0, 0), PINK_TEKS);
            let jalur = Rect::from_min_size(kartu.left_top() + vec2(38.0, 150.0), vec2(kartu.width() - 76.0, 14.0));
            p.rect_filled(jalur, 7.0, Color32::from_white_alpha(30));
            let t = ui.input(|i| i.time) as f32;
            let isi = if frac < 0.0 {
                let x = (t * 0.8).fract();
                Rect::from_min_max(pos2(jalur.left() + jalur.width() * (x - 0.25).max(0.0), jalur.top()), pos2(jalur.left() + jalur.width() * x.min(1.0), jalur.bottom()))
            } else {
                Rect::from_min_size(jalur.min, vec2((jalur.width() * frac).max(14.0), jalur.height()))
            };
            p.rect_filled(isi, 7.0, PEACH);
            if frac >= 0.0 {
                p.text(jalur.right_top() + vec2(0.0, -12.0), Align2::RIGHT_BOTTOM, format!("{:.0}%", frac * 100.0), huruf(15.0, 2), PEACH);
            }
            ui.ctx().request_repaint();
        });
    }

    fn lapisan_pesan(&mut self, ctx: &egui::Context) {
        let layar = ctx.content_rect();
        if let Some(e) = self.galat.clone() {
            egui::Area::new(Id::unique("galat")).order(egui::Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -40.0)).show(ctx, |ui| {
                egui::Frame::new().fill(MARUN).corner_radius(26).inner_margin(egui::Margin::symmetric(24, 14)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("Gagal: {e}")).font(huruf(15.0, 1)).color(Color32::WHITE));
                        ui.add_space(12.0);
                        if ui.add(egui::Button::new(egui::RichText::new("Tutup").font(huruf(14.0, 1)).color(MARUN)).fill(PEACH).corner_radius(14)).clicked() {
                            self.galat = None;
                        }
                    });
                });
            });
        }
        let sekarang = ctx.input(|i| i.time);
        if let Some((t, mulai)) = &self.toast {
            let umur = sekarang - mulai;
            if umur > 5.0 && self.demo.is_none() {
                self.toast = None;
                return;
            }
            let a = if self.demo.is_some() { 1.0 } else { ((5.0 - umur) / 0.4).clamp(0.0, 1.0) as f32 * (umur / 0.2).clamp(0.0, 1.0) as f32 };
            let gal = ctx.fonts_mut(|f| f.layout_no_wrap(t.clone(), huruf(16.0, 1), Color32::WHITE));
            let r = Rect::from_center_size(pos2(layar.center().x, layar.bottom() - 60.0 + 12.0 * (1.0 - a)), vec2(gal.size().x + 92.0, 58.0));
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("toast")));
            p.rect_filled(r, 29.0, MARUN.gamma_multiply(a));
            let c = r.left_center() + vec2(30.0, 0.0);
            p.circle_filled(c, 17.0, PEACH.gamma_multiply(a));
            ikon(&p, c, 13.0, Ikon::Centang, MARUN.gamma_multiply(a));
            p.text(c + vec2(30.0, 0.0), Align2::LEFT_CENTER, t, huruf(16.0, 1), Color32::WHITE.gamma_multiply(a));
            ctx.request_repaint();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.terima_pesan();
        self.terima_tulis();
        self.pemuat.terima(&ctx);
        let layar = ui.max_rect();
        self.latar(ui, layar);
        let isi = layar.shrink(24.0);
        let kiri = Rect::from_min_max(isi.min, pos2(isi.right() - LEBAR_PANEL - 22.0, isi.bottom()));
        let kanan = Rect::from_min_max(pos2(isi.right() - LEBAR_PANEL, isi.top()), isi.max);
        let p = ui.painter().clone();
        for r in [kiri, kanan] {
            bayangan(&p, r, 40.0, 1.0);
            p.rect_filled(r, 40.0, KARTU);
        }
        if !self.dipilih {
            self.beranda(ui, kiri, kanan);
        } else {
            match self.halaman.clone() {
                Halaman::Orang => self.halaman_orang(ui, kiri),
                Halaman::Detail(s) => self.halaman_detail(ui, kiri, s),
                Halaman::Cari => self.halaman_cari(ui, kiri),
            }
            self.panel_tulis(ui, kanan);
        }
        self.penampil(&ctx);
        self.lapisan_proses(&ctx);
        self.lapisan_pesan(&ctx);
        self.langkah_demo();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.album.simpan.simpan();
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::pindai::{Foto, Kelompok, WajahFoto};

    /// Tombol "Bukan dia" harus tetap ada saat mouse diam di atasnya, dan kliknya tidak membuka foto.
    #[test]
    fn tombol_bukan_dia_bisa_diklik() {
        let ctx = egui::Context::default();
        let mut app = App::kosong(ctx.clone(), Simpanan::default());
        let foto = (0..2).map(|i| Foto { path: format!("tidak-ada-{i}.jpg").into(), wajah: vec![WajahFoto { bbox: [0.0, 0.0, 9.0, 9.0], kel: Some(0), sembunyi: false, patung: false }] }).collect();
        app.album.hasil = Hasil { foto, kelompok: vec![Kelompok { cent: vec![1.0], anggota: vec![(0, 0), (1, 0)], nama: None, campur: false }] };
        let siapa = Siapa::Kelompok(0);
        let layar = Rect::from_min_size(Pos2::ZERO, vec2(380.0, 400.0));
        let mut t = 0.0;
        let mut maju = |app: &mut App, events: Vec<egui::Event>| {
            t += 0.05;
            let mut hasil = None;
            let input = egui::RawInput { screen_rect: Some(layar), time: Some(t), predicted_dt: 0.05, events, ..Default::default() };
            ctx.run_ui(input, |ui| hasil = hasil.or(app.grid_foto(ui, layar, &[0, 1], Some(&siapa)))).textures_delta.clear();
            hasil
        };
        let klik = |pos, pressed| vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }];
        // foto pertama: x 12..~185, y 12..~185; tombolnya di 44 px paling bawah
        let (tengah, tombol) = (pos2(90.0, 70.0), pos2(90.0, 160.0));
        for _ in 0..3 {
            maju(&mut app, vec![]);
        }
        for pos in [tengah, tombol] {
            maju(&mut app, vec![egui::Event::PointerMoved(pos)]);
            for _ in 0..40 {
                maju(&mut app, vec![]);
                assert!(pos == tengah || ctx.read_response(Id::unique(("bukan", 0usize))).is_some(), "tombol menghilang");
            }
        }
        maju(&mut app, klik(tombol, true));
        assert_eq!(maju(&mut app, klik(tombol, false)), Some(0));
        assert!(app.lihat.is_none());
        // klik di luar tombol tetap membuka foto
        maju(&mut app, vec![egui::Event::PointerMoved(tengah)]);
        maju(&mut app, klik(tengah, true));
        assert_eq!(maju(&mut app, klik(tengah, false)), None);
        assert!(app.lihat.is_some());
    }

    /// Gambar kecil dipakai dari simpanan walaupun foto aslinya sudah tidak ada, dan yang terlihat dibaca lebih dulu.
    #[test]
    fn gambar_kecil_disimpan() {
        let dir = std::env::temp_dir().join(format!("tw-gambar-{}", std::process::id()));
        // SAFETY: tidak ada tes lain yang memakai TW_DATA
        unsafe { std::env::set_var("TW_DATA", &dir) };
        std::fs::create_dir_all(&dir).unwrap();
        let foto = dir.join("a.png");
        image::RgbImage::from_fn(600, 400, |x, _| image::Rgb([(x / 3) as u8, 90, 200])).save(&foto).unwrap();
        let kotak = [50.0, 40.0, 120.0, 130.0];
        let henti = AtomicBool::new(false);
        crate::gambar::lengkapi(&[(foto.clone(), vec![kotak])], 1, &henti);
        std::fs::remove_file(&foto).unwrap();
        for w in [None, Some(&kotak)] {
            let g = crate::gambar::ambil(&foto, w).expect("gambar tersimpan");
            assert!((g.w, g.h) == (260, 260) && g.px[2] > 150);
        }
        assert!(crate::gambar::ambil(&foto, Some(&[1.0, 1.0, 9.0, 9.0])).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
