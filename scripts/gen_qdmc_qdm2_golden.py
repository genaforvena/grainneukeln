#!/usr/bin/env python3
"""Regenerate the QDMC/QDM2 AIFC fixtures and golden JSON (oracle-owned).

Writes tests/reference/qdmc_qdm2/*.aif (deterministic payloads) and
tests/reference/qdmc_qdm2_golden.json (ffmpeg 6.1.1 s16le decode of each fixture).
Tolerance: tests/reference/TOLERANCES.md "AIFC QDMC and QDM2 decode".

Usage: python3 scripts/gen_qdmc_qdm2_golden.py [--check]
  --check  verify committed fixtures/golden match a fresh generation (no writes).
"""
import hashlib
import json
import os
import random
import struct
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REF = os.path.join(ROOT, "tests", "reference")
FIX = os.path.join(REF, "qdmc_qdm2")
GOLDEN = os.path.join(REF, "qdmc_qdm2_golden.json")


def ext80(rate):
    if rate == 0:
        return b"\0" * 10
    exp = rate.bit_length() - 1
    mant = rate << (63 - exp)
    return struct.pack(">H", exp + 16383) + struct.pack(">Q", mant)


def chunk(cid, data):
    out = cid + struct.pack(">I", len(data)) + data
    if len(data) & 1:
        out += b"\0"
    return out


def aifc(ch, rate, wave, audio, comm_tag=b"QDM2", wave_before=False,
         comm_ch=None, comm_rate=None):
    if comm_ch is None:
        comm_ch = ch
    if comm_rate is None:
        comm_rate = rate
    body = b"AIFC"
    body += chunk(b"FVER", struct.pack(">I", 0xA2805140))
    if wave_before:
        body += chunk(b"wave", wave)
    comm = struct.pack(">H", comm_ch) + struct.pack(">I", 0) + struct.pack(">H", 16)
    comm += ext80(comm_rate) + comm_tag + b"\0\0"
    body += chunk(b"COMM", comm)
    if not wave_before:
        body += chunk(b"wave", wave)
    body += chunk(b"SSND", struct.pack(">II", 0, 0) + audio)
    return b"FORM" + struct.pack(">I", 4 + len(body)) + body


# ---- QDM2 packets (ffmpeg qdm2.c checksum: sum(bytes) == 257*b[2]+2*b[3] mod 65536)
def qdm2_packet(checksum, block_align, subs, kind=2, rng=None):
    n = checksum
    b = bytearray(n)
    b[0] = kind
    b[1] = min(255, n - 2)
    pos = 2
    adjustable = []
    for typ, payload in subs:
        b[pos] = typ
        b[pos + 1] = len(payload)
        pos += 2
        b[pos:pos + len(payload)] = payload
        adjustable.extend(range(pos, pos + len(payload)))
        pos += len(payload)
    limit = min(n, 2 + 255)
    for i in range(pos, limit):
        b[i] = rng.randrange(0, 16)
        adjustable.append(i)
    T = 257 * b[2] + 2 * b[3]
    need = (T - sum(b)) % 65536
    if need > sum(255 - b[i] for i in adjustable):
        need -= 65536
    if need > 0:
        for i in adjustable:
            add = min(need, 255 - b[i])
            b[i] += add
            need -= add
            if need == 0:
                break
    elif need < 0:
        need = -need
        for i in adjustable:
            sub = min(need, b[i])
            b[i] -= sub
            need -= sub
            if need == 0:
                break
    assert (257 * b[2] + 2 * b[3] - sum(b)) % 65536 == 0
    return bytes(b[:block_align])


def qdm2_synth(checksum, block_align, rng, kind=2, with_fft=False, with_level=False):
    budget = min(checksum, 257) - 2 - 6
    use = []
    if with_level:
        p = bytes(rng.randrange(64) for _ in range(min(12, budget // 6)))
        use.append((13, p))
        budget -= len(p) + 2
    if with_fft:
        fl = min(24, budget // 3)
        p = bytes(rng.randrange(256) for _ in range(fl))
        use.append((16 + rng.randrange(4), p))
        budget -= fl + 2
    n10 = max(2, budget * 6 // 10)
    n11 = max(2, budget // 5)
    n12 = max(0, budget - n10 - n11)
    for t, ln in ((10, n10), (11, n11), (12, n12)):
        if ln > 0:
            use.append((t, bytes(rng.randrange(256) for _ in range(ln))))
    return qdm2_packet(checksum, block_align, use, kind=kind, rng=rng)


def qdm2_wave(ch=1, rate=44100, bitrate=128000, group_size=1024, fft=256,
              checksum=64, block_align=64, tag=b"frmaQDM2"):
    e = bytearray()
    e += tag
    e += struct.pack(">I", 36)
    e += b"QDCA"
    e += struct.pack(">I", 0)
    e += struct.pack(">I", ch)
    e += struct.pack(">I", rate)
    e += struct.pack(">I", bitrate)
    e += struct.pack(">I", group_size)
    e += struct.pack(">I", fft)
    e += struct.pack(">I", checksum)
    e += struct.pack(">I", block_align)
    return bytes(e)


# ---- QDMC frames (canonical Huffman tables from ffmpeg qdmc.c)
HUFFTAB = [
    [(1, 2), (10, 7), (26, 9), (22, 9), (24, 9), (14, 9), (8, 6), (6, 5), (7, 5), (9, 7), (30, 9), (32, 10), (13, 10), (20, 9), (28, 9), (12, 7), (15, 11), (36, 12), (0, 12), (34, 10), (18, 9), (11, 9), (16, 9), (5, 3), (2, 3), (4, 3), (3, 2)],
    [(1, 1), (2, 2), (3, 4), (8, 9), (9, 10), (0, 10), (13, 8), (7, 7), (6, 6), (17, 5), (4, 4), (5, 4)],
    [(18, 3), (16, 3), (22, 7), (8, 10), (4, 10), (3, 9), (2, 8), (23, 8), (10, 8), (11, 7), (21, 5), (20, 4), (1, 7), (7, 10), (5, 10), (9, 9), (6, 10), (25, 11), (26, 12), (27, 13), (0, 13), (24, 9), (12, 6), (13, 5), (14, 4), (19, 3), (15, 3), (17, 2)],
    [(2, 4), (14, 6), (26, 7), (31, 8), (32, 9), (35, 9), (7, 5), (10, 5), (22, 7), (27, 7), (19, 7), (20, 7), (4, 5), (13, 5), (17, 6), (15, 6), (8, 5), (5, 4), (28, 7), (33, 9), (36, 11), (38, 12), (42, 14), (45, 16), (44, 18), (0, 18), (46, 17), (43, 15), (40, 13), (37, 11), (39, 12), (41, 12), (34, 8), (16, 6), (11, 5), (9, 4), (1, 2), (3, 4), (30, 7), (29, 7), (23, 6), (24, 6), (18, 6), (6, 4), (12, 5), (21, 6), (25, 6)],
    [(1, 2), (3, 3), (4, 4), (5, 5), (6, 6), (7, 7), (8, 8), (0, 8), (2, 1)],
    [(2, 2), (1, 2), (3, 4), (7, 4), (6, 5), (5, 6), (0, 6), (4, 4), (8, 2)],
]
CODE_PREFIX = [
    0x0, 0x1, 0x2, 0x3, 0x4, 0x6, 0x8, 0xA, 0xC, 0x10, 0x14, 0x18, 0x1C, 0x24, 0x2C, 0x34, 0x3C,
    0x4C, 0x5C, 0x6C, 0x7C, 0x9C, 0xBC, 0xDC, 0xFC, 0x13C, 0x17C, 0x1BC, 0x1FC, 0x27C, 0x2FC,
    0x37C, 0x3FC, 0x4FC, 0x5FC, 0x6FC, 0x7FC, 0x9FC, 0xDFC, 0xFFC, 0x13FC, 0x17FC, 0x1BFC,
    0x1FFC, 0x27FC, 0x2FFC, 0x37FC, 0x3FFC, 0x4FFC, 0x5FFC, 0x6FFC, 0x7FFC, 0x9FFC, 0xBFFC,
    0xDFFC, 0xFFFC, 0x13FFC, 0x17FFC, 0x1BFFC, 0x1FFFC, 0x27FFC, 0x2FFFC, 0x37FFC, 0x3FFFC,
]
NOISE_BANDS_SIZE = [19, 14, 11, 9, 4, 2, 0]
NOISE_BANDS_SELECTOR = [4, 3, 2, 1, 0, 0, 0]


def _build_syms():
    out = []
    for tab in HUFFTAB:
        code = 0
        d = {}
        for first, ln in tab:
            sym = first - 1
            d[sym] = (ln, code)
            code += 1 << (32 - ln)
        assert code == 1 << 32
        out.append(d)
    return out


SYMS = _build_syms()


def sym_code_bits(tab_idx, sym):
    ln, code = SYMS[tab_idx][sym]
    v = 0
    for k in range(ln):
        v |= ((code >> (31 - k)) & 1) << k
    return v, ln


class BW:
    def __init__(self):
        self.data = bytearray(6)
        self.bitlen = 0

    def bit(self, b):
        byte = 6 + (self.bitlen >> 3)
        if byte >= len(self.data):
            self.data.append(0)
        if b:
            self.data[byte] |= 1 << (self.bitlen & 7)
        self.bitlen += 1

    def write(self, value, n):
        for k in range(n):
            self.bit(0 if k >= n else ((value >> k) & 1))

    def emit_vlc(self, tab_idx, sym):
        v, n = sym_code_bits(tab_idx, sym)
        self.write(v, n)

    def emit_get_vlc(self, tab_idx, final_v):
        for s in range(len(CODE_PREFIX)):
            if CODE_PREFIX[s] <= final_v:
                width = s >> 2
                if final_v < CODE_PREFIX[s] + (1 << width):
                    self.emit_vlc(tab_idx, s)
                    self.write(final_v - CODE_PREFIX[s], width)
                    return
        raise ValueError(final_v)


def qdmc_params(ch, rate, bitrate):
    if rate >= 32000:
        x, frame_bits = 28000, 13
    elif rate >= 16000:
        x, frame_bits = 20000, 12
    else:
        x, frame_bits = 16000, 11
    if ch == 2:
        x = 3 * x // 2
    sel = max(0, min(6, int((bitrate * 3.0 / x + 0.5) // 1)))
    return frame_bits, 1 << frame_bits, 1 << (frame_bits - 5), NOISE_BANDS_SELECTOR[sel]


def qdmc_frame(rng, ch, rate, bitrate, checksum_size):
    frame_bits, frame_size, group_size, band_index = qdmc_params(ch, rate, bitrate)
    bw = BW()
    bands = NOISE_BANDS_SIZE[band_index]
    for _c in range(ch):
        for _b in range(bands):
            s0 = rng.choice([0, 0, 1, 2, 2, 3, 4, 6, 7, 8])
            v = s0
            if v & 1:
                v += 1
            else:
                v = -v
            lastval = int(v / 2)
            bw.emit_vlc(0, s0)
            j = 0
            while j < 15:
                max_len = min(15, 15 - j)
                possible = [L for L in range(1, max_len + 1) if (L - 1) in SYMS[1]]
                L = 1 if rng.random() < 0.6 else rng.choice(possible)
                bw.emit_get_vlc(1, L - 1)
                s2 = rng.choice([0, 0, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 7, 8, 9, 10, 11])
                bw.emit_vlc(0, s2)
                lastval = lastval + (s2 + 1) // 2 if (s2 & 1) else lastval - int(s2 / 2)
                j += L
    total_bits = (checksum_size - 6) * 8
    for group in range(5):
        gs = 1 << (frame_bits - group - 1)
        pos2 = 0
        i = 1
        groups_left = 5 - group
        while pos2 < frame_size:
            budget_left = total_bits - bw.bitlen - 40 * groups_left
            if budget_left < 80 or i >= gs - 2:
                bw.emit_vlc(3, 45)
                bw.write(0, 11)
                freq = i + CODE_PREFIX[45]
                while freq >= gs - 1:
                    freq += 2 - gs
                    pos2 += gs
                if pos2 >= frame_size:
                    break
                i = freq + 1
            else:
                max_delta = gs - 2 - i
                cands = [s for s in range(0, 46) if CODE_PREFIX[s] <= max_delta and s in SYMS[3]]
                if not cands:
                    continue
                s3 = rng.choice(cands[: min(len(cands), 8)]) if rng.random() < 0.5 else rng.choice(cands)
                width = s3 >> 2
                extra_max = min((1 << width) - 1, max_delta - CODE_PREFIX[s3])
                extra = rng.randrange(0, extra_max + 1) if extra_max > 0 else 0
                bw.emit_vlc(3, s3)
                bw.write(extra, width)
                freq = i + CODE_PREFIX[s3] + extra
            if ch > 1:
                bw.write(rng.randrange(0, 4), 2)
            amp_syms = [s for s in SYMS[2] if s >= 0]
            bw.emit_vlc(2, rng.choice(amp_syms[:18]) if rng.random() < 0.8 else rng.choice(amp_syms))
            bw.write(rng.randrange(0, 8), 3)
            i = freq + 1
    if bw.bitlen > total_bits:
        raise ValueError("frame overflow")
    data = bytearray((bytes(bw.data) + bytes(checksum_size))[:checksum_size])
    data[0:4] = b"QMC\x01"
    s = (226 + sum(data[6:checksum_size])) & 0xFFFF
    data[4:6] = s.to_bytes(2, "little")
    return bytes(data)


def qdmc_wave(ch=1, rate=44100, bitrate=128000, fft=256, checksum=128,
              block_align=128, tag=b"frmaQDMC"):
    e = bytearray()
    e += tag
    e += struct.pack(">I", 36)
    e += b"QDCA"
    e += struct.pack(">I", 0)
    e += struct.pack(">I", ch)
    e += struct.pack(">I", rate)
    e += struct.pack(">I", bitrate)
    e += struct.pack(">I", 0)
    e += struct.pack(">I", fft)
    e += struct.pack(">I", checksum)
    e += struct.pack(">I", block_align)
    return bytes(e)


def build_fixtures():
    rng = random.Random(20261222)
    fx = {}

    # ---- QDMC
    f8000 = qdmc_frame(rng, 1, 8000, 2000, 128)
    w = qdmc_wave(ch=1, rate=8000, bitrate=2000, fft=64, checksum=128, block_align=128)
    fx["qdmc-mono-8000.aif"] = aifc(1, 8000, w, f8000 + f8000, comm_tag=b"QDMC")
    fx["qdmc-refuse-no-wave.aif"] = aifc(1, 8000, b"", f8000, comm_tag=b"QDMC")
    fx["qdmc-refuse-block-align-0.aif"] = aifc(
        1, 8000, qdmc_wave(ch=1, rate=8000, bitrate=2000, fft=64, checksum=128, block_align=0),
        f8000, comm_tag=b"QDMC")
    fx["qdmc-refuse-channels-3.aif"] = aifc(
        1, 8000, qdmc_wave(ch=3, rate=8000, bitrate=2000, fft=64, checksum=128, block_align=128),
        f8000, comm_tag=b"QDMC")
    fx["qdmc-refuse-bad-fft-200.aif"] = aifc(
        1, 8000, qdmc_wave(ch=1, rate=8000, bitrate=2000, fft=200, checksum=128, block_align=128),
        f8000, comm_tag=b"QDMC")

    # ---- QDM2
    p = qdm2_synth(256, 256, rng, kind=3, with_fft=True, with_level=True)
    p2 = qdm2_synth(256, 256, rng, kind=3, with_fft=True)
    w = qdm2_wave(ch=1, rate=44100, bitrate=128000, group_size=1024, fft=256,
                  checksum=256, block_align=256)
    fx["qdm2-mono-f256.aif"] = aifc(1, 44100, w, p + p2)

    ps = qdm2_synth(192, 192, rng, kind=3, with_fft=True)
    ps2 = qdm2_synth(192, 192, rng, kind=3, with_fft=True, with_level=True)
    ws = qdm2_wave(ch=2, rate=44100, bitrate=128000, group_size=1024, fft=128,
                   checksum=192, block_align=192)
    fx["qdm2-stereo-f128.aif"] = aifc(2, 44100, ws, ps + ps2)

    # block_align 300 > checksum 64: two 300-byte blocks, 4 frames per block
    wb = qdm2_wave(ch=1, rate=44100, bitrate=128000, group_size=1024, fft=256,
                   checksum=64, block_align=300)
    blk = qdm2_synth(64, 64, rng, kind=3, with_fft=True) + b"\0" * 236
    fx["qdm2-blockalign-300.aif"] = aifc(1, 44100, wb, blk + blk)

    # block_align 64 < checksum 128: ffmpeg refuses every packet shorter than checksum_size
    p128 = qdm2_synth(128, 128, rng, with_fft=True)
    wb2 = qdm2_wave(ch=1, rate=44100, bitrate=128000, group_size=1024, fft=256,
                    checksum=128, block_align=64)
    fx["qdm2-refuse-blockalign-lt-checksum.aif"] = aifc(1, 44100, wb2, p128 * 3)

    # COMM rate is ignored for QDM2; wave rate is authoritative
    wrate = qdm2_wave(ch=1, rate=96000, bitrate=128000, group_size=1024, fft=256,
                      checksum=64, block_align=64)
    fx["qdm2-wave-rate-96000.aif"] = aifc(1, 44100, wrate, p)
    fx["qdm2-refuse-wave-rate0.aif"] = aifc(
        1, 44100, qdm2_wave(ch=1, rate=0, checksum=64, block_align=64), p)
    fx["qdm2-refuse-wave-rate-max.aif"] = aifc(
        1, 44100, qdm2_wave(ch=1, rate=0xFFFFFFFF, checksum=64, block_align=64), p)
    fx["qdm2-refuse-no-wave.aif"] = aifc(1, 44100, b"", p)
    fx["qdm2-refuse-block-align0.aif"] = aifc(
        1, 44100, qdm2_wave(ch=1, rate=44100, checksum=64, block_align=0), p)

    # valid first packet, then a checksum-invalid packet: ffmpeg keeps the decoded prefix
    good = qdm2_synth(64, 64, rng, kind=3, with_fft=True)
    bad = bytearray(qdm2_synth(64, 64, rng, kind=3, with_fft=True))
    bad[-1] ^= 0x5A
    w64 = qdm2_wave(ch=1, rate=44100, checksum=64, block_align=64)
    fx["qdm2-bad-checksum-tail.aif"] = aifc(1, 44100, w64, good + bytes(bad) + good)

    return fx


def reference_decode(data):
    with tempfile.NamedTemporaryFile(suffix=".aif", delete=False) as f:
        f.write(data)
        path = f.name
    try:
        ff = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-f", "s16le", "-"],
                            capture_output=True)
        if ff.returncode != 0:
            return {"refused": True}
        pr = subprocess.run(
            ["ffprobe", "-v", "error", "-select_streams", "a:0",
             "-show_entries", "stream=channels,sample_rate", "-of", "csv=p=0", path],
            capture_output=True, text=True)
        sr, ch = [int(x) for x in pr.stdout.strip().split(",")[:2]]
        raw = ff.stdout
        samples = list(struct.unpack("<%dh" % (len(raw) // 2), raw))
        return {
            "refused": False,
            "channels": ch,
            "sample_rate": sr,
            "frames": len(samples) // ch,
            "sha256_s16le": hashlib.sha256(raw).hexdigest(),
            "samples": samples,
        }
    finally:
        os.unlink(path)


def main():
    check = "--check" in sys.argv[1:]
    fx = build_fixtures()
    golden = {
        "generator": "scripts/gen_qdmc_qdm2_golden.py",
        "command": "python3 scripts/gen_qdmc_qdm2_golden.py",
        "reference": "ffmpeg 6.1.1 (`ffmpeg -v error -i FILE -f s16le -`)",
        "tolerance": "tests/reference/TOLERANCES.md section 'AIFC QDMC and QDM2 decode'",
        "files": {},
    }
    for name in sorted(fx):
        golden["files"][name] = reference_decode(fx[name])
    golden_text = json.dumps(golden, indent=1, sort_keys=False) + "\n"

    if check:
        ok = True
        for name, data in fx.items():
            path = os.path.join(FIX, name)
            if not os.path.exists(path) or open(path, "rb").read() != data:
                print("FIXTURE DIFF", name)
                ok = False
        try:
            if open(GOLDEN).read() != golden_text:
                print("GOLDEN DIFF")
                ok = False
        except OSError:
            print("GOLDEN MISSING")
            ok = False
        print("CHECK", "OK" if ok else "FAILED", len(fx), "fixtures")
        sys.exit(0 if ok else 2)

    os.makedirs(FIX, exist_ok=True)
    for name, data in fx.items():
        with open(os.path.join(FIX, name), "wb") as f:
            f.write(data)
    with open(GOLDEN, "w") as f:
        f.write(golden_text)
    acc = sum(1 for v in golden["files"].values() if not v["refused"])
    print(f"wrote {len(fx)} fixtures ({acc} decoded, {len(fx) - acc} refused) to {FIX}")


if __name__ == "__main__":
    main()
