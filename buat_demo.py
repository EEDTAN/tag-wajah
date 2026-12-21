"""Foto contoh bergambar kartun + demo.json untuk gambar layar README (tanpa wajah sungguhan).

    python buat_demo.py <folder>
lalu: TW_DEMO=<folder> TW_SHOT=layar.png TagWajah.exe
"""
import json
import os
import random
import sys

from PIL import Image, ImageDraw, ImageFilter

random.seed(7)
OUT = sys.argv[1] if len(sys.argv) > 1 else "demo"
os.makedirs(OUT, exist_ok=True)
W, H = 1200, 900

# (nama, kulit, rambut, gaya, warna baju, aksesori)
ORANG = [
    ("Ibu", (236, 192, 160), (40, 30, 30), "jilbab", (196, 40, 90), (150, 30, 80)),
    ("Ayah", (205, 150, 110), (30, 25, 25), "pendek", (40, 110, 170), "peci"),
    ("Dika", (225, 175, 135), (25, 20, 20), "acak", (250, 250, 250), None),
    ("Sari", (240, 200, 170), (60, 35, 25), "panjang", (250, 190, 80), None),
    ("Nenek", (225, 185, 150), (230, 230, 230), "jilbab", (120, 70, 140), (235, 235, 240)),
    ("Raka", (200, 145, 105), (20, 15, 15), "pendek", (60, 160, 110), "kacamata"),
    (None, (215, 165, 125), (50, 40, 35), "pendek", (180, 120, 60), None),
    (None, (238, 196, 165), (90, 50, 30), "panjang", (90, 120, 200), None),
]

LATAR = [
    ((150, 205, 240), (225, 240, 250), "langit"),
    ((120, 200, 175), (190, 230, 210), "kamar"),
    ((245, 215, 190), (250, 235, 220), "kamar"),
    ((140, 190, 120), (200, 230, 170), "kebun"),
    ((235, 180, 190), (250, 225, 230), "pesta"),
]


def latar(d, jenis, a, b):
    for y in range(H):
        t = y / H
        d.line([(0, y), (W, y)], fill=tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3)))
    if jenis == "langit":
        d.ellipse([920, 70, 1060, 210], fill=(255, 236, 160))
        for x in range(-50, W, 180):
            d.polygon([(x, 700), (x + 120, 520), (x + 260, 700)], fill=(120, 170, 120))
        d.rectangle([0, 700, W, H], fill=(150, 190, 120))
    elif jenis == "kamar":
        d.rectangle([80, 90, 330, 330], fill=(250, 250, 245), outline=(200, 200, 200), width=8)
        d.line([(205, 90), (205, 330)], fill=(200, 200, 200), width=6)
        d.rectangle([0, 740, W, H], fill=tuple(max(0, c - 40) for c in a))
    elif jenis == "kebun":
        for x in range(0, W, 140):
            d.rectangle([x + 55, 360, x + 75, 720], fill=(110, 80, 50))
            d.ellipse([x, 250, x + 130, 420], fill=(80, 150, 80))
        d.rectangle([0, 720, W, H], fill=(110, 160, 90))
    else:
        for x in range(0, W, 90):
            d.ellipse([x, 60, x + 50, 110], fill=random.choice([(250, 120, 140), (255, 210, 110), (150, 200, 250)]))
        d.rectangle([0, 740, W, H], fill=(230, 160, 170))


def orang(d, o, cx, cy, r):
    nama, kulit, rambut, gaya, baju, aks = o
    # badan
    d.rounded_rectangle([cx - r * 1.6, cy + r * 0.9, cx + r * 1.6, cy + r * 4.2], radius=int(r * 0.9), fill=baju)
    if gaya == "jilbab":
        d.ellipse([cx - r * 1.25, cy - r * 1.25, cx + r * 1.25, cy + r * 1.35], fill=aks)
        d.polygon([(cx - r * 1.25, cy), (cx + r * 1.25, cy), (cx + r * 1.5, cy + r * 1.9), (cx - r * 1.5, cy + r * 1.9)], fill=aks)
    if gaya == "panjang":
        d.rounded_rectangle([cx - r * 1.15, cy - r * 1.05, cx + r * 1.15, cy + r * 1.6], radius=int(r * 0.7), fill=rambut)
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=kulit)
    if gaya in ("pendek", "panjang"):
        d.chord([cx - r * 1.03, cy - r * 1.08, cx + r * 1.03, cy + r * 0.5], 180, 360, fill=rambut)
    if gaya == "acak":
        for k in range(9):
            x = cx - r + k * r / 4
            d.ellipse([x - r * 0.3, cy - r * 1.2, x + r * 0.3, cy - r * 0.5], fill=rambut)
    if aks == "peci":
        d.rounded_rectangle([cx - r * 0.85, cy - r * 1.35, cx + r * 0.85, cy - r * 0.6], radius=int(r * 0.15), fill=(30, 30, 40))
    # mata, pipi, senyum
    for s in (-1, 1):
        ex = cx + s * r * 0.38
        d.ellipse([ex - r * 0.11, cy - r * 0.12, ex + r * 0.11, cy + r * 0.14], fill=(40, 30, 30))
        d.ellipse([ex - r * 0.2, cy + r * 0.25, ex + r * 0.05 * s + r * 0.12, cy + r * 0.42], fill=(245, 150, 150))
        if aks == "kacamata":
            d.ellipse([ex - r * 0.27, cy - r * 0.27, ex + r * 0.27, cy + r * 0.27], outline=(30, 30, 30), width=max(2, int(r * 0.06)))
    d.arc([cx - r * 0.38, cy + r * 0.05, cx + r * 0.38, cy + r * 0.6], 20, 160, fill=(120, 40, 50), width=max(2, int(r * 0.08)))


# rencana foto: siapa saja di tiap foto
foto = []
susunan = [[0, 1], [0, 1, 2, 3], [2, 3], [0, 4], [1, 5], [0, 1, 2, 3, 4], [2, 5], [3], [0], [4, 0, 3], [1, 2], [5, 6], [0, 3], [2], [1, 4],
           [0, 1, 4], [3, 7], [2, 3, 5], [0, 2], [1], [4], [6, 0], [3, 0, 1], [5], [2, 6], [7, 3], [0, 1, 2], [4, 2], [1, 3], [0, 5]]
for i, siapa in enumerate(susunan):
    a, b, jenis = LATAR[i % len(LATAR)]
    im = Image.new("RGB", (W, H))
    d = ImageDraw.Draw(im)
    latar(d, jenis, a, b)
    n = len(siapa)
    r = {1: 150, 2: 125, 3: 105, 4: 92, 5: 80}[n]
    wajah = []
    for k, o in enumerate(siapa):
        cx = W * (k + 1) / (n + 1) + random.randint(-20, 20)
        cy = 380 + random.randint(-40, 40) + (30 if k % 2 else 0)
        orang(d, ORANG[o], cx, cy, r)
        # koordinat wajah di foto setengah ukuran (seperti yang dibaca aplikasi)
        wajah.append({"bbox": [(cx - r) / 2, (cy - r) / 2, (cx + r) / 2, (cy + r) / 2], "orang": o})
    im = im.filter(ImageFilter.SMOOTH)
    nama = f"IMG_2025{(i % 12) + 1:02d}{(i * 7) % 28 + 1:02d}_{100000 + i * 3711}.jpg"
    im.save(os.path.join(OUT, nama), quality=90)
    foto.append({"file": nama, "wajah": wajah})

json.dump({"foto": foto, "nama": [o[0] for o in ORANG], "ditulis": 12}, open(os.path.join(OUT, "demo.json"), "w"), indent=1)
print(len(foto), "foto contoh di", OUT)
