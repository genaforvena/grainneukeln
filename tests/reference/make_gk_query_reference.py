"""gk-query golden (oracle): Python `youtube/search.py` pure functions, yt_dlp stubbed.

Owned by oracle. Answers porter's request (inbox #203): one file-based golden, so the Rust tests read the
same bytes Python produced. Covers the network-free surface only: is_url, is_local_path, parse_query,
_similarity, _title_score, _channel_score, _duration_score, _format_duration, _format_views and
format_result_line. `search()` itself needs the network and is not covered here.

yt_dlp is replaced by an empty module before the file is loaded, so the import needs no install.
The generator is stdlib only; run it with the isolated interpreter from the repo root:

    python3 -I tests/reference/make_gk_query_reference.py

It writes tests/reference/gk_query_golden.json. Floats are written with repr (round-trip exact).
Never regenerate to match a Rust result. Tolerance: exact equality for strings and None, and for floats
the Rust side must match to 1e-12 (SequenceMatcher ratios are exact rationals of integer counts, so the
expected difference is zero).
"""
import hashlib
import importlib.util
import json
import os
import sys
import types

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SRC = os.path.join(ROOT, "youtube", "search.py")
OUT = os.path.join(ROOT, "tests", "reference", "gk_query_golden.json")

sys.modules["yt_dlp"] = types.ModuleType("yt_dlp")  # stub: the import must not reach the network
spec = importlib.util.spec_from_file_location("gk_query_ref_search", SRC)
S = importlib.util.module_from_spec(spec)
spec.loader.exec_module(S)

URLS = [
    "https://www.youtube.com/watch?v=abc",
    "http://example.com/x",
    "  https://youtu.be/xyz  ",
    "HTTPS://upper.case",
    "www.youtube.com/watch?v=1",
    "Radiohead Karma Police",
    "",
    None,
]
PATHS = [
    "/music/a.mp3",
    "./rel/b.wav",
    "../up/c.flac",
    "~/home/d.ogg",
    "Radiohead Karma Police",
    "song.MP3",
    "song.m4a",
    "no_extension",
    "   ",
    "",
    None,
]
QUERIES = [
    "Radiohead - Karma Police",
    "Radiohead – Karma Police",
    "Radiohead — Karma Police",
    "Radiohead − Karma Police",
    "radiohead + karma police",
    "radiohead+karma police",
    "karma police by radiohead",
    "karma police",
    "  spaced   out   query  ",
    "",
    None,
    "A - B - C",
    "Artist -",
]
SIM_PAIRS = [
    ("Radiohead - Karma Police", "Radiohead - Karma Police"),
    ("Karma Police (Official Audio)", "Radiohead - Karma Police"),
    ("abc", "xyz"),
    ("", "anything"),
    ("Hello, World!", "hello world"),
    ("Ünïcode Tëst", "unicode test"),
]
TITLE_CASES = [
    ("Radiohead - Karma Police (Official Audio)", "Radiohead", "Karma Police"),
    ("Karma Police", "Radiohead", "Karma Police"),
    ("Karma Police cover by someone", "Radiohead", "Karma Police"),
    ("anything", "Radiohead", ""),
    ("Radiohead - Karma Police", "", "Karma Police"),
]
CHANNEL_CASES = [
    ({"channel": "Radiohead - Topic", "uploader": ""}, "Radiohead"),
    ({"channel": "RadioheadVEVO", "uploader": ""}, "Radiohead"),
    ({"channel": "", "uploader": "Radiohead"}, "Radiohead"),
    ({"channel": "Random Fan", "uploader": "randomfan"}, "Radiohead"),
    ({"channel": "Radiohead Official Artist Channel", "uploader": ""}, "Radiohead"),
    ({"channel": "Radiohead", "uploader": ""}, ""),
    ({}, "Radiohead"),
]
DURATIONS = [None, 0, 15, 119, 120, 240, 360, 361, 600, 3600]
FMT_DURATIONS = [None, 0, 59.9, 61, 119.5, 3599, 3600, 3661.7]
FMT_VIEWS = [None, 0, 1, 999, 1000, 12345, 999999, 1000000, 2500000]
RESULT_LINES = [
    ("Karma Police", "Radiohead - Topic", 264, 1234567, 1),
    ("Karma Police (cover)", "fan", None, None, None),
    ("Long mix", "dj", 3661.7, 999, 12),
]


def main():
    cases = {
        "is_url": [{"in": v, "out": S.is_url(v)} for v in URLS],
        "is_local_path": [{"in": v, "out": S.is_local_path(v)} for v in PATHS],
        "parse_query": [
            {"in": q, "out": list(S.parse_query(q))} for q in QUERIES
        ],
        "similarity": [
            {"a": a, "b": b, "out": S._similarity(a, b)} for a, b in SIM_PAIRS
        ],
        "title_score": [
            {"entry_title": t, "artist": ar, "title": ti, "out": S._title_score(t, ar, ti)}
            for t, ar, ti in TITLE_CASES
        ],
        "channel_score": [
            {
                "channel": e.get("channel", ""),
                "uploader": e.get("uploader", ""),
                "artist": ar,
                "out": S._channel_score(e, ar),
            }
            for e, ar in CHANNEL_CASES
        ],
        "duration_score": [{"in": d, "out": S._duration_score(d)} for d in DURATIONS],
        "format_duration": [{"in": d, "out": S._format_duration(d)} for d in FMT_DURATIONS],
        "format_views": [{"in": n, "out": S._format_views(n)} for n in FMT_VIEWS],
        "format_result_line": [
            {
                "title": t,
                "channel": c,
                "duration": d,
                "view_count": v,
                "idx": i,
                "out": S.format_result_line(
                    {"title": t, "channel": c, "duration": d, "view_count": v}, i
                ),
            }
            for t, c, d, v, i in RESULT_LINES
        ],
    }
    with open(SRC, "rb") as f:
        src_sha = hashlib.sha256(f.read()).hexdigest()
    doc = {
        "generator": "tests/reference/make_gk_query_reference.py",
        "command": "python3 -I tests/reference/make_gk_query_reference.py",
        "source": "youtube/search.py",
        "source_sha256": src_sha,
        "python": sys.version.split()[0],
        "yt_dlp": "stubbed (empty module)",
        "cases": cases,
    }
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(doc, f, ensure_ascii=False, indent=1, sort_keys=False)
        f.write("\n")
    print(f"wrote {OUT} ({sum(len(v) for v in cases.values())} cases, source sha256 {src_sha[:12]})")


if __name__ == "__main__":
    main()
