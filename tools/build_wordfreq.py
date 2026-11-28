"""Regenerate the offline index with Python and wordfreq==3.1.1."""

import itertools
import unicodedata
import zlib
from importlib.metadata import version
from pathlib import Path

from wordfreq import freq_to_zipf, get_frequency_dict

assert version("wordfreq") == "3.1.1"
languages = dict(ar="Arabic", bg="Bulgarian", bn="Bengali", ca="Catalan", cs="Czech",
                 da="Danish", de="German", el="Greek", en="English", es="Spanish", fa="Persian",
                 fi="Finnish", fr="French", he="Hebrew", hi="Hindi", hu="Hungarian",
                 id="Indonesian", **{"is": "Icelandic"}, it="Italian", ja="Japanese", ko="Korean",
                 nl="Dutch", pl="Polish", pt="Portuguese", ru="Russian", sv="Swedish", tr="Turkish",
                 uk="Ukrainian", ur="Urdu", vi="Vietnamese", zh="Simplified Chinese")
root = Path(__file__).resolve().parents[1] / "assets" / "wordfreq"
root.mkdir(exist_ok=True)
words = {}
frequent = set()
for code, name in languages.items():
    for word, frequency in get_frequency_dict(code).items():
        if word.isalpha() and len(word) <= 64 and (word.isascii() or all('LATIN' in unicodedata.name(c, '') for c in word)):
            if frequency >= 1e-7:
                frequent.add(word)
            words.setdefault(word, []).append(f'{name}:{round(freq_to_zipf(frequency) * 100)}')
with (root / 'blocks.bin').open('wb') as blocks, (root / 'index.tsv').open('w', encoding='utf-8', newline='\n') as index:
    blocks.write((root / 'NOTICE.md').read_text(encoding='utf8').encode('utf8'))
    for keys in itertools.batched(sorted(frequent), 512):
        print(keys[0], blocks.tell(), sep='\t', file=index)
        block = '\n'.join(w + '\t' + '\t'.join(words[w]) for w in keys).encode()
        blocks.write(zlib.compress(block, 9))
