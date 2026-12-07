"""gk-query ranking golden (oracle): Python `youtube/search.py` ranking, yt_dlp stubbed.

Owned by oracle. Covers the network-free ranking surface that porter ported in 3433054 and 29d3683:
_variant_adjustment, _entry_score, _normalize_url, _video_id_of, rank_entries. Each case is written
from Python's own output; nothing here is derived from the Rust side.

    python3 -I tests/reference/make_gk_query_rank_reference.py

It writes tests/reference/gk_query_rank_golden.json. Tolerances, fixed BEFORE any Rust comparison:
strings, None, ints and the `_rank` index are exact; every float (scores) must match within an
absolute 1e-12. Never regenerate to match a Rust result.
"""
import hashlib
import importlib.util
import json
import os
import sys
import types

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SRC = os.path.join(ROOT, "youtube", "search.py")
OUT = os.path.join(ROOT, "tests", "reference", "gk_query_rank_golden.json")

sys.modules["yt_dlp"] = types.ModuleType("yt_dlp")  # stub: the import must not reach the network
spec = importlib.util.spec_from_file_location("gk_query_rank_ref_search", SRC)
S = importlib.util.module_from_spec(spec)
spec.loader.exec_module(S)

ENTRIES = [
    {"id": "a1", "url": "https://www.youtube.com/watch?v=a1", "title": "Karma Police",
     "channel": "Radiohead - Topic", "duration": 262, "view_count": 1000000},
    {"id": "a2", "url": "https://www.youtube.com/watch?v=a2", "title": "Karma Police (Cover)",
     "channel": "Some Fan", "duration": 200, "view_count": 500},
    {"id": "a1", "url": "https://youtu.be/a1", "title": "Karma Police dup", "channel": "dup", "duration": 262},
    {"url": "b7", "title": "Karma Police Live", "uploader": "RadioheadVEVO", "duration": 25, "view_count": 0},
    {"id": "c3", "title": None, "channel": None, "uploader": "Radiohead", "duration": None},
    {"url": "", "id": "c4", "title": "Karma Police", "duration": 700, "view_count": 12345},
    {"url": None, "id": None, "title": "nourl"},
    {},
    None,
    {"url": "http://example.com/watch?x=1&v=zz9", "title": "Karma Police lyrics", "channel": "Radiohead",
     "duration": 240},
    {"url": "https://www.youtube.com/watch?v=r1", "title": "Karma Police (Acoustic Remix) Live",
     "channel": "Radiohead", "duration": 301, "view_count": 77},
    {"url": "https://www.youtube.com/watch?v=r2", "title": "Creep (Radio Edit)", "channel": "Radiohead - Topic",
     "duration": 239, "view_count": 2500000},
    {"url": "https://www.youtube.com/watch?v=r3", "title": "Creep Instrumental Karaoke", "channel": "Karaoke Club",
     "duration": 3700, "view_count": 999},
    {"url": "https://www.youtube.com/watch?v=r4", "title": "creep", "uploader": "Radiohead",
     "duration": 0, "view_count": 1},
]
RANK_QUERIES = ["Radiohead - Karma Police", "karma police", "Creep", "Creep cover by Radiohead", "", None]

VARIANT_TITLES = [
    "Karma Police",
    "Karma Police (Cover)",
    "Karma Police Live at Glastonbury",
    "Karma Police remix by DJ",
    "Karma Police acoustic version",
    "Karma Police Instrumental",
    "Karma Police Karaoke",
    "Creep (Radio Edit) reaction video",
    "Music Video ft. singer",
    "",
]
VARIANT_QUERIES = ["karma police", "karma police live", "karma police cover", "creep remix", "", "acoustic live"]

ENTRY_SCORE_CASES = [
    # (entry index in ENTRIES, query, orig_rank)
    (0, "Radiohead - Karma Police", 0),
    (1, "Radiohead - Karma Police", 1),
    (3, "karma police", 3),
    (5, "Radiohead - Karma Police", 5),
    (4, "Creep", 4),
    (10, "Creep cover by Radiohead", 10),
    (11, "Creep", 11),
    (12, "Creep", 12),
    (9, "Radiohead - Karma Police", 9),
]

NORM_URLS = ["", "abc", "http://x", "https://youtu.be/xyz", "dQw4w9WgXcQ", "HTTP://upper"]
VID_URLS = [
    "https://youtu.be/xyz?t=3",
    "https://www.youtube.com/watch?feature=x&v=ab%20c+d",
    "https://www.youtube.com/watch?x=1",
    "https://example.com/watch?v=q",
    "",
    "https://www.youtube.com/watch?v=",
    "https://www.youtube.com/watch?v=first&v=second",
    "https://m.youtube.com/watch?v=mobile1",
    "https://youtu.be/",
    "https://youtube.com/watch?v=noww#frag",
]


def entry_obj(e):
    return None if e is None else e


def main():
    cases = {
        "variant_adjustment": [
            {"title": t, "query_lc": q, "out": S._variant_adjustment(t, q)}
            for t in VARIANT_TITLES
            for q in VARIANT_QUERIES
        ],
        "entry_score": [],
        "normalize_url": [{"in": u, "out": S._normalize_url(u)} for u in NORM_URLS],
        "video_id_of": [{"in": u, "out": S._video_id_of(u)} for u in VID_URLS],
        "rank_entries": [],
    }
    for idx, q, rank in ENTRY_SCORE_CASES:
        e = ENTRIES[idx]
        artist, title = S.parse_query(q)
        cases["entry_score"].append({
            "entry": idx, "query": q, "orig_rank": rank,
            "artist": artist, "title": title,
            "out": S._entry_score(e, artist, title, q, rank),
        })
    for q in RANK_QUERIES:
        out = S.rank_entries(ENTRIES, q)
        cases["rank_entries"].append({
            "query": q,
            "out": [
                {"url": r["url"], "title": r["title"], "channel": r["channel"],
                 "duration": r["duration"], "view_count": r["view_count"],
                 "score": r["score"], "_rank": r["_rank"]}
                for r in out
            ],
        })
    with open(SRC, "rb") as f:
        src_sha = hashlib.sha256(f.read()).hexdigest()
    doc = {
        "generator": "tests/reference/make_gk_query_rank_reference.py",
        "command": "python3 -I tests/reference/make_gk_query_rank_reference.py",
        "source": "youtube/search.py",
        "source_sha256": src_sha,
        "python": sys.version.split()[0],
        "yt_dlp": "stubbed (empty module)",
        "tolerance": {"float_abs": 1e-12, "exact": "strings, None, ints, _rank"},
        "entries": ENTRIES,
        "cases": cases,
    }
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(doc, f, ensure_ascii=False, indent=1)
        f.write("\n")
    n = sum(len(v) for v in cases.values())
    print(f"wrote {OUT} ({n} cases, source sha256 {src_sha[:12]})")


if __name__ == "__main__":
    main()
