"""Bangun installer Windows: python bangun.py -> rilis\\TagWajah-<versi>-Setup.exe

Butuh Rust (cargo), Inno Setup 6, dan DLL dari paket `onnxruntime-directml` (versi dengan
dukungan kartu grafis). TW_ORT = folder berisi onnxruntime.dll dan DirectML.dll, bawaan folder
onnxruntime\\capi hasil ekstrak wheel-nya di D:\\tag-wajah-build\\dml. Isi TW_UJI_FOTO dengan
folder foto agar hasil build dicoba memindai dulu (--uji).
"""
import os
import re
import shutil
import subprocess
import sys

DIR = os.path.dirname(os.path.abspath(__file__))
versi = re.search(r'^version = "(.+)"', open(os.path.join(DIR, "Cargo.toml"), encoding="utf-8").read(), re.M).group(1)
capi = os.environ.get("TW_ORT", r"D:\tag-wajah-build\dml\onnxruntime\capi")
if not os.path.exists(os.path.join(capi, "DirectML.dll")):
    sys.exit(f"DirectML.dll tidak ada di {capi} (isi TW_ORT)")

subprocess.run(["cargo", "build", "--release"], cwd=DIR, check=True)
target = os.environ.get("CARGO_TARGET_DIR", os.path.join(DIR, "target"))
iscc = next(p for p in (os.path.expandvars(r"%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"),
                        r"C:\Program Files (x86)\Inno Setup 6\ISCC.exe") if os.path.exists(p))
isi = os.path.join(DIR, "build", "TagWajah")
shutil.rmtree(isi, ignore_errors=True)
os.makedirs(isi)
shutil.copy2(os.path.join(target, "release", "TagWajah.exe"), isi)
for f in os.listdir(capi):
    if f.endswith(".dll"):
        shutil.copy2(os.path.join(capi, f), isi)
if os.environ.get("TW_UJI_FOTO"):
    hasil = os.path.join(DIR, "build", "uji.txt")
    subprocess.run([os.path.join(isi, "TagWajah.exe"), "--uji", os.environ["TW_UJI_FOTO"], hasil], check=True)
    teks = open(hasil, encoding="utf-8").read().strip()
    print(teks)
    if not teks.startswith("OK"):
        sys.exit(f"Uji gagal: {teks}")
os.makedirs(os.path.join(DIR, "rilis"), exist_ok=True)
subprocess.run([iscc, "/Q", f"/DVersi={versi}", f"/DSumber={isi}", f"/DKeluar={os.path.join(DIR, 'rilis')}", "installer.iss"], cwd=DIR, check=True)
print("Selesai:", os.path.join(DIR, "rilis", f"TagWajah-{versi}-Setup.exe"))
