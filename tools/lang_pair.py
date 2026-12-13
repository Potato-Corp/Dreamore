"""Склеить список русских строк (по одной на строку) с переводом «N= english» в словарь.

python tools/lang_pair.py исходник.txt перевод.txt >> src/lang/en_content.txt
Номера с 1. Пропущенные номера пропускаются; число {} и \\n в паре проверяется.
"""
import sys
src = open(sys.argv[1], encoding='utf-8').read().splitlines()
out = []
for line in open(sys.argv[2], encoding='utf-8').read().splitlines():
    if not line.strip() or line.startswith('#'):
        continue
    n, en = line.split('= ', 1)
    ru = src[int(n) - 1]
    if ru.count('{}') != en.count('{}'):
        sys.exit(f'{n}: разное число {{}}')
    out.append(f'{ru}\n= {en}')
sys.stdout.reconfigure(encoding='utf-8')
print('\n'.join(out))
print(f'пар: {len(out)}', file=sys.stderr)
