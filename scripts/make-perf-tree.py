#!/usr/bin/env python3
"""H7 performans ağacı: N dosyalık karışık, tekrarlanabilir bir klasör üretir (spec §13: 10k dosya metadata < 5 sn).
Kullanım: scripts/make-perf-tree.py <hedef_dizin> [--files 10000] [--seed 1]
İçerik: küçük txt/md/csv/json metinleri (Türkçe, NFD adlar dahil), boş png/jpg/zip/pdf baytları, 40 alt klasör, node_modules tuzağı."""
import argparse, os, random, unicodedata, pathlib

TR_WORDS = "kira sözleşmesi fatura dekont rapor sunum tablo ekran görüntüsü kurulum arşiv İstanbul Çanakkale ılık yıl müşteri ödeme icra dilekçe talimat rehber".split()
EXTS = ["txt"] * 20 + ["md"] * 10 + ["csv"] * 5 + ["json"] * 5 + ["png"] * 25 + ["jpg"] * 15 + ["pdf"] * 12 + ["zip"] * 5 + ["docx"] * 3

def main():
    ap = argparse.ArgumentParser(); ap.add_argument("dest"); ap.add_argument("--files", type=int, default=10000); ap.add_argument("--seed", type=int, default=1)
    a = ap.parse_args(); rng = random.Random(a.seed)
    root = pathlib.Path(a.dest); root.mkdir(parents=True, exist_ok=True)
    dirs = [root] + [root / f"klasör_{i:02d}" / (f"alt_{j}" if j else "") for i in range(20) for j in range(2)]
    dirs = [d if str(d).rstrip("/") else d.parent for d in dirs]
    for d in dirs: d.mkdir(parents=True, exist_ok=True)
    (root / "node_modules" / "paket").mkdir(parents=True, exist_ok=True)
    for i in range(200): (root / "node_modules" / "paket" / f"mod{i}.js").write_text("// ignore\n")
    (root / ".env").write_text("SECRET=1\n")
    for i in range(a.files):
        d = rng.choice(dirs); ext = rng.choice(EXTS)
        words = " ".join(rng.sample(TR_WORDS, 3))
        name = f"{words} {i}.{ext}"
        if i % 50 == 0: name = unicodedata.normalize("NFD", name)  # macOS NFD taklidi
        p = d / name
        if ext in ("txt", "md", "csv", "json"):
            body = " ".join(rng.choice(TR_WORDS) for _ in range(rng.randint(20, 120)))
            p.write_text(f"{words}\n{body}\n" if ext != "json" else '{"başlık": "%s", "metin": "%s"}' % (words, body))
        else:
            p.write_bytes(bytes([0]) * rng.randint(100, 4000))
    print(f"{a.files} dosya → {root}")

if __name__ == "__main__": main()
