"""Writes tts/compare.json: `compare_words` of worker/main.py on fixed and seeded random texts, for `cargo test`.

usage: runtime/python/python.exe worker-rs/parity/compare_cases.py      (needs sea_g2p; run it again when compare_words changes)

The cases with `said` are compared as the engine reads both texts: tts/heard_numbers.json holds sent texts with what Whisper Small
heard in their takes (v1.0.32, 2026-12-31), and NUMBERS makes random ones. `said` is the normaliser's output for each text.
"""
import json, random, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / 'worker'))
import main as worker  # noqa: E402

FIXED = [
    ('', ''), ('', 'xin chào'), ('Xin chào.', ''), ('Xin chào.', 'xin chào'), ('Lục Minh', 'Lục Minh Lục Minh'),
    ('[nghỉ 0.5s] Xin <en>hello</en> chào [cười] bạn', 'xin hello chào bạn'), ('[ NGHI 300ms ] Dạ [Thở Dài]', 'dạ'),
    ('Trời xanh, gió rét, sông dài', 'chời sanh dó dét xông dài'), ('các bạn đang khác', 'cát bạng đan khát'),
    ('gì giờ giặt', 'dì dờ dặc'), ('ng n c t ch tr', 'n ng t c tr ch'), ('60km/h và 1.500.000 đồng_x', '60 km h và 1500000 đồng x'),
    ('một hai ba bốn năm sáu bảy tám chín mười một hai ba bốn năm sáu', 'một'), ('ĐỒNG İstanbul ΟΔΟΣ ẞ', 'đồng i̇stanbul οδος ß'),
    ('Phở bò', 'phở bò'), ('a\u00a0b\u2028c\u0301d', 'a b c d'), ('a b a b a b', 'b a b a'), ('x [nghỉ] y [pause 1 sec] z', 'x y z'),
]
POOL = 'một hai ba trăm chăm sang xang giang dang rang các cát bàn bàng [nghỉ] [cười] Dạ, <en>team</en> 12 3.5 _'.split()
NUMBERS = '1.500.000VND 1 triệu 500.000 đồng 25.000đ 15h30 15 giờ 30 phút 5–10 km 60km/h 60 kmh 20% 35°C 120m2 mét vuông năm 2026 ngày 30/12/2026 XXI ngàn uỷ ủy hoà lẻ một hai [nghỉ] <en>team</en> TP.HCM $50 0912 5 năm 5 2,5 năm tháng ngày một tư âm linh'.split()


def main():
    rng, cases = random.Random(20261230), list(FIXED)
    for _ in range(500):
        a = [rng.choice(POOL) for _ in range(rng.randint(0, 24))]
        b = [w for w in a if rng.random() > 0.15]
        for _ in range(rng.randint(0, 4)):
            b.insert(rng.randint(0, len(b)), rng.choice(POOL))
        cases.append((' '.join(a), ' '.join(b)))
    out = []
    for expected, heard in cases:
        wer, mismatches = worker.compare_words(expected, heard)
        out.append({'expected': expected, 'heard': heard, 'wer': float(wer), 'mismatches': mismatches})
    pairs = FIXED + json.loads((HERE / 'tts' / 'heard_numbers.json').read_text(encoding='utf-8'))
    for _ in range(400):
        a = [rng.choice(NUMBERS) for _ in range(rng.randint(1, 10))]
        pairs.append((' '.join(a), ' '.join(rng.choice(NUMBERS) if rng.random() < 0.2 else w for w in a if rng.random() > 0.1)))
    for expected, heard in pairs:
        said = {}
        wer, mismatches = worker.compare_words(expected, heard, lambda t: said.setdefault(t, worker.spoken(t)))
        out.append({'expected': expected, 'heard': heard, 'said': said, 'wer': float(wer), 'mismatches': mismatches})
    body = '[\n' + ',\n'.join(json.dumps(c, ensure_ascii=False) for c in out) + '\n]\n'
    (HERE / 'tts' / 'compare.json').write_text(body, encoding='utf-8', newline='\n')
    print(len(out), 'cases')


if __name__ == '__main__':
    main()
