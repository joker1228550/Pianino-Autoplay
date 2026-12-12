"""Generate T08 inputs or compare 3.18.7 dispatch estimates with the Rust probe."""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import random
import sys


def corpus():
    rng = random.Random(3187)
    for case in range(1500):
        hold = rng.choice([30, 31, 40, 45, 60, 90])
        gap = rng.choice([8, 11, 18, 20, 21, 23, 40])
        lead = rng.choice([2, 3, 4, 7, 14])
        burst = rng.choice([1, 2, 3, 5, 7, 128])
        delay = rng.choice([0, 2, 3, 4, 5, 12, 17])
        p99 = rng.choice([0, 1.999, 2, 2.001, 3, 3.1, 5, 9.01])
        t = 0
        step = 1000 if case < 800 else 1
        notes = []
        for _ in range(rng.randint(2, 10)):
            for pitch in sorted(rng.sample(range(36, 50), rng.randint(1, 5))):
                duration = rng.randrange(1000, 320000, step)
                notes.append(f"{t},{duration},{pitch}")
            t += rng.randrange(13000, 230000, step)
        yield ' '.join(map(str, [case, hold, gap, lead, burst, delay, p99, *notes]))


def micros(ms):
    return round(float(ms) * 1000)


def results():
    rust = Path(sys.argv[1]).read_text().splitlines()
    if len(rust) != 3000:
        raise ValueError("Expected 3000 Rust rows")
    reference = None
    if len(sys.argv) == 3:
        reference = Path(sys.argv[2]).read_text().splitlines()
        if len(reference) != len(rust):
            raise ValueError("Incomplete reference")
    counts = Counter()
    cases = list(corpus())
    canonical = []
    for row, data in enumerate(rust):
        case, mode, hold, late, dispatch, fits, conflicts, index, at = data.split()
        notes = cases[int(case)].split()[7:]
        if divmod(row, 2) != (int(case), int(mode)) or notes[int(index)].split(',')[0] != at:
            raise ValueError(data)
        shared = [case, mode, hold, late, dispatch, fits, conflicts]
        canonical.append(' '.join(shared))
        if reference is not None:
            n, m, h, l, d, v, c = reference[row].split()
            sim = max(micros(d), 90001 if float(d) > 90 else 0)
            if [n, m, h, str(micros(l)), str(sim), v.lower(), c] != shared:
                raise ValueError((data, reference[row]))
        kind = 'pass' if fits == 'true' else 'plan' if int(late) > 90000 else 'dispatch'
        counts[(mode, kind)] += 1
    print(sorted(counts.items()))
    for title, rows, expected in [
        ('Input', cases, '452405722c5b8d6294e929e6ab6ba956f8306fa410c7bf58cf7728663baba299'),
        ('Reference', canonical, 'b9a2792fc934373f0cac3744ed4f2d8bb22457bf685286da22b31d63d701570b'),
        ('With note index', rust, '2ae42b36c748798672fc0b2b00f05ad2506a9bc310f2eaf86f20a18d94375f87'),
    ]:
        actual = sha256(('\n'.join(rows) + '\n').encode()).hexdigest()
        print(title, actual)
        if actual != expected:
            raise ValueError(title)


if __name__ == '__main__':
    if len(sys.argv) == 1:
        print(*corpus(), sep='\n')
    elif len(sys.argv) in (2, 3):
        results()
    else:
        raise SystemExit('check.py [rust-report [dotnet-report]]')
