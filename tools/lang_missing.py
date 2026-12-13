"""Русские строки кода и контента без английского перевода в src/lang/*.txt.

python tools/lang_missing.py [папка_или_файл ...] [--out файл] [--all]
Без аргументов — весь src и assets/content. Пишет список «файл:строка  текст» (или --all: все, с переводом тоже).
Строки format! приводятся к ключам словаря: {name}, {:.1} -> {}.
Пропускаются комментарии, тесты, логи (info!/warn!/println!...), assert/expect/panic.
"""
import os, re, sys, glob

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CYR = re.compile(r'[А-Яа-яЁё]')
LIT = re.compile(r'(?<![A-Za-z0-9_])"((?:[^"\\]|\\.)*)"')
SKIP_CALL = re.compile(r'\b(info|warn|error|debug|trace|println|eprintln|print|eprint|assert|assert_eq|assert_ne|debug_assert|panic|unreachable|todo)!\s*\(|\.expect\(|\bwrite_log\(|\blog\w*\(')


def keys_from_dict():
    exact, templates = set(), []
    for p in sorted(glob.glob(os.path.join(ROOT, 'src', 'lang', '*.txt'))):
        key = None
        for line in open(p, encoding='utf-8').read().splitlines():
            if line.startswith('= ') or line == '=':
                if key is not None:
                    if '{}' in key:
                        templates.append(key)
                    exact.add(key)
                key = None
            elif line and not line.startswith('#'):
                key = line
    return exact, templates


def norm(lit):
    s = lit.replace('\\"', '"').replace('\\\\', '\\')
    s = re.sub(r'\{\{', '\x01', s)
    s = re.sub(r'\}\}', '\x02', s)
    s = re.sub(r'\{[^{}]*\}', '{}', s)
    return s.replace('\x01', '{').replace('\x02', '}')


def covered(s, exact, templates):
    if s in exact:
        return True
    for t in templates:
        parts = t.split('{}')
        rx = '^' + '(.*?)'.join(re.escape(p) for p in parts) + '$'
        if re.match(rx, s, re.S):
            return True
    # строки из нескольких строк переводятся построчно
    if '\\n' in s:
        return all((not CYR.search(l)) or covered(l, exact, templates) for l in s.split('\\n'))
    return False


def rust_strings(path):
    text = open(path, encoding='utf-8').read()
    cut = text.find('#[cfg(test)]')
    if cut >= 0:
        text = text[:cut]
    out = []
    for n, line in enumerate(text.splitlines(), 1):
        st = line.strip()
        if st.startswith('//') or SKIP_CALL.search(line):
            continue
        code = line.split(' //')[0] if '"' not in line.split(' //')[-1] else line
        for m in LIT.finditer(code):
            lit = m.group(1)
            if CYR.search(lit):
                out.append((n, norm(lit)))
    return out


def ron_strings(path):
    out = []
    for n, line in enumerate(open(path, encoding='utf-8').read().splitlines(), 1):
        if line.strip().startswith('//'):
            continue
        for m in LIT.finditer(line):
            lit = m.group(1)
            if CYR.search(lit):
                out.append((n, lit.replace('\\"', '"')))
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    out_path = None
    if '--out' in sys.argv:
        out_path = sys.argv[sys.argv.index('--out') + 1]
        args = [a for a in args if a != out_path]
    show_all = '--all' in sys.argv
    exact, templates = keys_from_dict()
    targets = args or [os.path.join(ROOT, 'src'), os.path.join(ROOT, 'assets', 'config')]
    files = []
    for t in targets:
        if os.path.isdir(t):
            for dp, _, fs in os.walk(t):
                files += [os.path.join(dp, f) for f in fs if (f.endswith('.rs') or f.endswith('.ron')) and f != 'tests.rs' and 'testworld' not in f and 'patchworld' not in f]
        else:
            files.append(t)
    lines, total, missing = [], 0, 0
    seen = set()
    for f in sorted(files):
        rel = os.path.relpath(f, ROOT)
        for n, s in (ron_strings(f) if f.endswith('.ron') else rust_strings(f)):
            total += 1
            ok = covered(s, exact, templates)
            if not ok:
                missing += 1
            if (show_all or not ok) and (rel, s) not in seen:
                seen.add((rel, s))
                lines.append(f'{rel}:{n}\t{s}')
    report = '\n'.join(lines) + '\n'
    if out_path:
        open(out_path, 'w', encoding='utf-8').write(report)
    else:
        sys.stdout.reconfigure(encoding='utf-8')
        sys.stdout.write(report)
    print(f'строк: {total}, без перевода: {missing}', file=sys.stderr)


if __name__ == '__main__':
    main()
