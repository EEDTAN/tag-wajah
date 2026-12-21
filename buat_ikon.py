"""Ikon aplikasi: label tag peach dengan siluet wajah, di atas kotak marun. python buat_ikon.py"""
from PIL import Image, ImageDraw

S = 1024
im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(im)
# kotak marun bergradasi
grad = Image.new("RGBA", (S, S))
gd = ImageDraw.Draw(grad)
for y in range(S):
    t = y / S
    gd.line([(0, y), (S, y)], fill=(int(0x86 + (0x55 - 0x86) * t), int(0x16 + (0x09 - 0x16) * t), int(0x3E + (0x27 - 0x3E) * t), 255))
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle([40, 40, S - 40, S - 40], radius=230, fill=255)
im.paste(grad, (0, 0), mask)
# label tag peach (ujung runcing di kiri atas, diputar sedikit)
tag = Image.new("RGBA", (S, S), (0, 0, 0, 0))
td = ImageDraw.Draw(tag)
x1, y1, x2, y2 = 300, 250, 800, 770
td.rounded_rectangle([x1 + 90, y1, x2, y2], radius=90, fill=(0xF9, 0xC9, 0x9A, 255))
td.polygon([(x1 - 20, (y1 + y2) // 2), (x1 + 200, y1 + 2), (x1 + 200, y2 - 2)], fill=(0xF9, 0xC9, 0x9A, 255))
td.ellipse([x1 + 70, (y1 + y2) // 2 - 38, x1 + 146, (y1 + y2) // 2 + 38], fill=(0, 0, 0, 0))
# siluet wajah marun di label
m = (0x6E, 0x10, 0x33, 255)
cx = 585
td.ellipse([cx - 105, 330, cx + 105, 540], fill=m)
td.pieslice([cx - 190, 560, cx + 190, 900], 180, 360, fill=m)
td.rectangle([x1, 731, x2 + 10, S], fill=(0, 0, 0, 0))
tag = tag.rotate(-12, resample=Image.BICUBIC, center=(S // 2, S // 2))
im.alpha_composite(tag)
im.resize((256, 256), Image.LANCZOS).save("ikon.png")
im.resize((256, 256), Image.LANCZOS).save("ikon.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
