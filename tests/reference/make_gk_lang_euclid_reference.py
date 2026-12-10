"""Golden edit lists for gk-lang `euclid K N` (docs/language.md, Evaluation order).

Independent of gk-mix: Bjorklund's algorithm (Toussaint's "Euclidean rhythms") written out here.
Slot = beat / N; hit time = round(cycle * beat + index * slot), tiled over the total length.
Run with `python3 -I`; the TSV goes to stdout. Columns: k, n, beat_ms, total_ms, place_ms.
"""
import math
import sys


def bjorklund(steps, pulses):
    pulses = min(steps, pulses)
    counts, remainders = [], [pulses]
    divisor = steps - pulses
    level = 0
    while True:
        counts.append(divisor // remainders[level])
        remainders.append(divisor % remainders[level])
        divisor = remainders[level]
        level += 1
        if remainders[level] <= 1:
            break
    counts.append(divisor)

    def build(lv):
        if lv == -1:
            return [0]
        if lv == -2:
            return [1]
        seq = []
        for _ in range(counts[lv]):
            seq += build(lv - 1)
        if remainders[lv] != 0:
            seq += build(lv - 2)
        return seq

    seq = build(level)
    # rotate so the cycle starts on a hit (E(k,n) with a hit at slot 0)
    i = seq.index(1)
    return seq[i:] + seq[:i]


# The 500 ms cases put hits on half milliseconds (E(3,8): 187.5; E(5,8): 312.5 and 187.5).
# Those are the tie cases of docs/language.md: a half millisecond rounds away from zero.
CASES = [(3, 8, 800.0, 800.0), (5, 8, 800.0, 800.0), (3, 8, 500.0, 500.0), (5, 8, 500.0, 500.0)]

sys.stdout.write("# k\tn\tbeat_ms\ttotal_ms\tplace_ms\n")
for k, n, beat, total in CASES:
    slot = beat / n
    pattern = bjorklund(n, k)
    times = []
    cycle = 0
    while cycle * beat < total:
        for i, hit in enumerate(pattern):
            t = cycle * beat + i * slot
            if hit and t < total:
                times.append(math.floor(t + 0.5))  # half away from zero for t >= 0
        cycle += 1
    sys.stdout.write(f"{k}\t{n}\t{beat:g}\t{total:g}\t{','.join(map(str, times))}\n")
