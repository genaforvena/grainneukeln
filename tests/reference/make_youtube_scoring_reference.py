"""youtube scoring golden (oracle): Python `youtube/search.py` ranking helpers, `_norm`, `_similarity`,
`_title_score`, `_channel_score`, `_duration_score`, `_variant_adjustment`, `_entry_score` and `rank_entries`
on three fixed entry lists. Asked for by porter (crates/gk-youtube scoring seam, commit f6b7dd8).

Owned by oracle. The functions run exactly as Python defines them; the yt-dlp import is stubbed (no network).
Nothing here is regenerated to match a Rust result.

    python3 -I tests/reference/make_youtube_scoring_reference.py

Writes tests/reference/youtube_scoring_golden.json, one list per function. Each entry is {"input", "output"}.
Tolerance: floats (scores) within 1e-9 absolute; strings, booleans, None, ints and the order of rank_entries
output: exact. Never loosen. `_similarity` at >=200 chars pins SequenceMatcher autojunk.
"""
import json
import os
import sys
import types

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "tests", "reference", "youtube_scoring_golden.json")

sys.modules["yt_dlp"] = types.ModuleType("yt_dlp")
sys.path.insert(0, ROOT)
from youtube import search as S  # noqa: E402

NORM = [
    "Radiohead - Karma Police", "  Karma   Police  ", "Karma-Police!!", "", None,
    "ÀÉÎ  Ünïcode", "Track 01 (Official Audio)", "a", "A_B_C", "tab\tnew\nline",
    "1234", "!!!", "Beyoncé - Halo (Live)", "x" * 50,
]

# (a, b) pairs; both are normalized by _similarity. Includes >=200-char pair (autojunk).
_LONG_A = ("the quick brown fox jumps over the lazy dog " * 6)[:230]
_LONG_B = ("the quick brown fox jumps over a lazy dog " * 6)[:230]
_LONG_C = ("completely unrelated text with other words " * 6)[:230]
SIMILARITY = [
    ("Radiohead Karma Police", "radiohead karma police"),
    ("Radiohead Karma Police", "Karma Police Radiohead"),
    ("abc", "abd"), ("abc", ""), ("", ""), (None, "x"), ("same", "same"),
    ("Karma Police (Official Audio)", "Radiohead - Karma Police"),
    ("!!!", "???"),
    (_LONG_A, _LONG_B),
    (_LONG_A, _LONG_C),
    (_LONG_A, _LONG_A),
    (_LONG_B, _LONG_A),
    ("x" * 250, "x" * 240 + "y" * 10),
]

# (entry_title, artist, title)
TITLE_SCORE = [
    ("Radiohead - Karma Police", "Radiohead", "Karma Police"),
    ("Karma Police", "Radiohead", "Karma Police"),
    ("Karma Police (Official Audio)", "Radiohead", "Karma Police"),
    ("Radiohead - Karma Police (Live)", "Radiohead", "Karma Police"),
    ("Karma Police cover by someone", "Radiohead", "Karma Police"),
    ("Totally different", "Radiohead", "Karma Police"),
    ("Anything", "", None),
    ("Karma Police", "", "Karma Police"),
    ("Karma Police", None, "Karma Police"),
    ("", "Radiohead", "Karma Police"),
    ("Radiohead - Karma Police", "Radiohead", ""),
]

# (entry dict, artist)
CHANNEL_SCORE = [
    ({"channel": "Radiohead - Topic", "uploader": ""}, "Radiohead"),
    ({"channel": "Radiohead Topic", "uploader": ""}, "Radiohead"),
    ({"channel": "RadioheadVEVO", "uploader": ""}, "Radiohead"),
    ({"channel": "Some Channel", "uploader": "RadioheadVEVO"}, "Radiohead"),
    ({"channel": "Radiohead", "uploader": ""}, "Radiohead"),
    ({"channel": "", "uploader": "Radiohead"}, "Radiohead"),
    ({"channel": "RadioheadOfficial", "uploader": ""}, "Radiohead"),
    ({"channel": "The Radiohead Fans", "uploader": ""}, "Radiohead"),
    ({"channel": "Fan Radiohead Stuff", "uploader": "x"}, "Radiohead"),
    ({"channel": "Random", "uploader": "Other"}, "Radiohead"),
    ({"channel": "Radiohead - Topic"}, ""),
    ({"channel": "Radiohead - Topic"}, None),
    ({}, "Radiohead"),
]

# duration values, including None and every boundary
DURATION_SCORE = [None, 0, 10, 29, 29.9, 30, 60, 89, 89.9, 90, 100, 119.9, 120, 200, 360,
                  360.1, 361, 500, 600, 600.5, 700, 900, 900.1, 1000, 3600]

# (entry_title, query_lc) — query_lc is already _norm(query), as _entry_score passes it.
VARIANT_ADJUSTMENT = [
    ("Karma Police", "karma police"),
    ("Karma Police (Cover)", "karma police"),
    ("Karma Police (Cover)", "karma police cover"),
    ("Karma Police Remix", "karma police"),
    ("Karma Police Remix", "karma police remix"),
    ("Karma Police Live", "karma police"),
    ("Karma Police Live", "karma police live"),
    ("Karma Police acoustic", "karma police"),
    ("Karma Police reaction", "karma police reaction"),
    ("Karma Police lyric video", "karma police"),
    ("Karma Police Lyric Video", "karma police lyric video"),
    ("Karma Police (Lyrics)", "karma police"),
    ("Karma Police slowed", "karma police"),
    ("Karma Police 8d audio", "karma police"),
    ("Cover Remix Live Acoustic", "karma police"),
    ("Karma Police mashup live", "karma police"),
    ("Karma Police (instrumental karaoke)", "karma police"),
    ("", "karma police"),
    (None, "karma police"),
    ("Karma Police covers", "karma police covers"),
]


def _entry_score_case(entry, artist, title, query, rank):
    return S._entry_score(entry, artist, title, query, rank)


ENTRY_SCORE = [
    {"entry": {"title": "Radiohead - Karma Police", "channel": "Radiohead - Topic", "duration": 262,
               "view_count": 50000000},
     "artist": "Radiohead", "title": "Karma Police", "query": "Radiohead - Karma Police", "rank": 3},
    {"entry": {"title": "Karma Police cover", "channel": "fan", "duration": 240, "view_count": 312},
     "artist": "Radiohead", "title": "Karma Police", "query": "Radiohead - Karma Police", "rank": 0},
    {"entry": {"title": "Karma Police live", "channel": "Radiohead", "duration": 300, "view_count": 1000},
     "artist": "Radiohead", "title": "Karma Police", "query": "Radiohead Karma Police live", "rank": 1},
    {"entry": {"title": "Karma Police", "channel": "x"}, "artist": "", "title": None,
     "query": "karma police", "rank": 10},
]

# rank_entries fixtures: yt_dlp flat-search-like entry lists, in YouTube relevance order.
FIXTURE_OFFICIAL = [
    {"id": "aaa111", "url": "https://www.youtube.com/watch?v=aaa111", "title": "Karma Police cover by fan",
     "channel": "FanChannel", "duration": 262, "view_count": 312},
    {"id": "bbb222", "url": "https://www.youtube.com/watch?v=bbb222", "title": "Radiohead - Karma Police",
     "channel": "Radiohead - Topic", "duration": 262, "view_count": 80000000},
    {"id": "ccc333", "url": "https://www.youtube.com/watch?v=ccc333", "title": "Radiohead - Karma Police (Live at Glastonbury)",
     "channel": "Radiohead", "duration": 420, "view_count": 2000000},
    {"id": "ddd444", "url": "https://www.youtube.com/watch?v=ddd444", "title": "Karma Police",
     "channel": "RadioheadVEVO", "duration": None, "view_count": None},
    {"id": "bbb222", "url": "https://www.youtube.com/watch?v=bbb222", "title": "dup of bbb222",
     "channel": "Radiohead - Topic", "duration": 262, "view_count": 80000000},
    {"id": "eee555", "url": "", "title": "no url", "channel": "x", "duration": 100},
    None,
    {"id": "fff666", "url": "fff666", "title": "Karma Police - Radiohead Remix", "channel": "DJ",
     "duration": 25, "view_count": 999999},
]
FIXTURE_NOISE = [
    {"id": "g1", "url": "https://www.youtube.com/watch?v=g1", "title": "Random Noise 10 min",
     "channel": "Noise", "duration": 600, "view_count": 5},
    {"id": "g2", "url": "https://www.youtube.com/watch?v=g2", "title": "White noise sleep",
     "channel": "Sleep", "duration": 3600, "view_count": 100000},
    {"id": "g3", "url": "https://www.youtube.com/watch?v=g3", "title": "Brown noise reaction",
     "channel": "Rx", "duration": 150, "view_count": 20},
]
FIXTURE_TOPIC_NO_DURATION = [
    {"id": "h1", "url": "https://youtu.be/h1", "title": "Track Title", "channel": "Artist - Topic",
     "duration": None, "view_count": 1200},
    {"id": "h2", "url": "https://youtu.be/h2", "title": "Artist - Track Title (Official Video)",
     "channel": "ArtistVEVO", "duration": 200, "view_count": 900000},
    {"id": "h3", "url": "https://youtu.be/h3", "title": "Artist Track Title lyrics",
     "channel": "Fan", "duration": 200, "view_count": 50},
]
RANK_FIXTURES = [
    {"name": "official_vs_cover", "entries": FIXTURE_OFFICIAL, "query": "Radiohead - Karma Police"},
    {"name": "noise_query", "entries": FIXTURE_NOISE, "query": "noise"},
    {"name": "topic_no_duration", "entries": FIXTURE_TOPIC_NO_DURATION, "query": "Artist Track Title"},
]


def _run(fn, inputs):
    return [{"input": v, "output": fn(v)} for v in inputs]


def _run_args(fn, cases):
    return [{"input": list(c), "output": fn(*c)} for c in cases]


def _rank_rows():
    rows = []
    for fx in RANK_FIXTURES:
        out = S.rank_entries(fx["entries"], fx["query"])
        rows.append({
            "name": fx["name"],
            "query": fx["query"],
            "entries": fx["entries"],
            "output": [{"url": r["url"], "title": r["title"], "channel": r["channel"],
                        "duration": r["duration"], "view_count": r["view_count"],
                        "score": r["score"], "_rank": r["_rank"]} for r in out],
        })
    return rows


golden = {
    "tolerance": {"score_abs": 1e-9},
    "norm": _run(S._norm, NORM),
    "similarity": _run_args(S._similarity, SIMILARITY),
    "title_score": _run_args(S._title_score, TITLE_SCORE),
    "channel_score": _run_args(S._channel_score, CHANNEL_SCORE),
    "duration_score": _run(S._duration_score, DURATION_SCORE),
    "variant_adjustment": _run_args(S._variant_adjustment, VARIANT_ADJUSTMENT),
    "entry_score": [{"input": c, "output": _entry_score_case(c["entry"], c["artist"], c["title"],
                                                         c["query"], c["rank"])} for c in ENTRY_SCORE],
    "rank_entries": _rank_rows(),
}

with open(OUT, "w", encoding="utf-8") as f:
    json.dump(golden, f, indent=2, ensure_ascii=True)
    f.write("\n")
print("wrote", OUT, {k: len(v) for k, v in golden.items() if isinstance(v, list)})
