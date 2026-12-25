"""Hitung vektor kalimat CLIP untuk pemeriksa patung -> src/patung.bin (dipakai app lewat include_bytes).

    python buat_patung.py <folder berisi tokenizer.json dan onnx/text.onnx> [vektor wajah .npy]

Model teks: Xenova/clip-vit-base-patch32 di Hugging Face (onnx/text_model_fp16.onnx).
Isi patung.bin (f32): rata-rata vektor kalimat ORANG (512), lalu untuk tiap kalimat BENDA: vektor (512), nilai tengah,
dan simpangan. Nilai tengah dan simpangan diukur dari sekitar 1.300 potongan wajah; tanpa berkas .npy dipakai KALIBRASI.
"""
import json, os, sys
import numpy as np, onnxruntime as ort
from tokenizers import Tokenizer

BENDA = [
    "a photo of a statue", "a close-up photo of a stone statue face", "a bronze sculpture of a head", "a golden buddha statue",
    "a photo of a lion statue", "a stone carving of a face", "a photo of a doll or toy figure", "a wax figure or mannequin",
    "a mascot costume with a big head", "an animatronic doll in a theme park", "a cartoon character face",
    "a drawing or illustration of a face", "a 3d rendered cartoon character", "a painting of a person", "a mural painted on a wall",
    "a logo with a face", "a printed poster of a face",
]
ORANG = [
    "a photo of a person", "a close-up photo of a man's face", "a close-up photo of a woman's face", "a photo of a woman wearing a hijab",
    "a photo of a child", "a photo of a baby", "a selfie of a person", "a photo of a person wearing glasses", "a photo of a person wearing a mask",
    "a photo of a person with a phone", "a black and white photo of a person", "a blurry photo of a person", "a side view of a person's face",
    "a person wearing traditional wedding clothes", "a person with heavy makeup", "a screenshot of a video of a person",
    "a photo of a person sleeping", "an old photo of a person",
]
KALIBRASI = [[-0.02312, 0.01022], [-0.03899, 0.01941], [-0.05059, 0.01521], [-0.04267, 0.01742], [-0.06254, 0.01369], [-0.03815, 0.01298], [-0.0157, 0.01442], [-0.01673, 0.01811], [-0.0313, 0.01786], [-0.02982, 0.01731], [-0.00062, 0.01317], [-0.02862, 0.00986], [-0.04025, 0.01825], [-0.01133, 0.00884], [-0.05954, 0.01239], [-0.01687, 0.01226], [-0.01424, 0.01395]]

DIR = os.path.dirname(os.path.abspath(__file__))
tok = Tokenizer.from_file(os.path.join(sys.argv[1], "tokenizer.json"))
tok.no_padding(); tok.no_truncation()
sesi = ort.InferenceSession(os.path.join(sys.argv[1], "onnx", "text.onnx"), providers=["CPUExecutionProvider"])
masukan = {i.name for i in sesi.get_inputs()}


def vektor(p):
    ids = np.array([tok.encode(p.lower()).ids], np.int64)
    v = sesi.run(["text_embeds"], {n: a for n, a in {"input_ids": ids, "attention_mask": np.ones_like(ids)}.items() if n in masukan})[0][0].astype("f4")
    return v / np.linalg.norm(v)


benda, orang = np.stack([vektor(p) for p in BENDA]), np.stack([vektor(p) for p in ORANG]).mean(0)
if len(sys.argv) > 2:
    v = np.load(sys.argv[2])
    s = v @ benda.T - (v @ orang)[:, None]
    tengah = np.median(s, 0)
    KALIBRASI = [[round(float(a), 5), round(float(b), 5)] for a, b in zip(tengah, np.median(abs(s - tengah), 0) * 1.48)]
    print("KALIBRASI =", json.dumps(KALIBRASI))
isi = [orang] + [np.concatenate([v, k]) for v, k in zip(benda, KALIBRASI, strict=True)]
np.concatenate(isi).astype("<f4").tofile(os.path.join(DIR, "src", "patung.bin"))
