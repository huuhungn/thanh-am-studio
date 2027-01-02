"""shard.py <i> <n>: lay out the i-th of n parts of the passages with preset voices where the exam scripts look for them."""
import json, sys
from pathlib import Path

i, n = int(sys.argv[1]), int(sys.argv[2])
d = json.load(open(Path(__file__).parent / 'preset.json', encoding='utf8'))
careful = d['careful'][i::n]
rest = [p['id'] for p in d['items28'] if p['id'] not in d['careful']][i::n]
app, exam = Path('C:/dev-cache/vang28-exam/app'), Path('D:/dev-cold/vang-work/round-2.8.0/exam')
app.mkdir(parents=True, exist_ok=True)
exam.mkdir(parents=True, exist_ok=True)
for v in ('27', '28'):
    rows = [p for p in d['items' + v] if p['id'] in careful + rest]
    json.dump(rows, open(app / f'items{v}.json', 'w', encoding='utf8'), ensure_ascii=False)
json.dump(careful, open(exam / 'careful.json', 'w'))
print(len(careful), 'careful of', len(careful + rest))
