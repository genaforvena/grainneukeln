"""youtube pure-function golden (oracle): Python `youtube/search.py` input classification, query parsing,
URL normalization and formatters. Owned by oracle. Asked for by porter (crates/gk-youtube, commit ccfc021).

The functions are called as Python defines them; the yt-dlp import is stubbed (only the network search uses it,
and none of these functions touch it). Nothing here is regenerated to match a Rust result.

    python3 -I tests/reference/make_youtube_reference.py

Writes tests/reference/youtube_pure_golden.json with one list per function. Each entry is {"input", "output"};
`null` is Python None. Tolerance: exact equality of every output, strings and None. Never loosen.
"""
import json
import os
import sys
import types

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "tests", "reference", "youtube_pure_golden.json")

sys.modules["yt_dlp"] = types.ModuleType("yt_dlp")
sys.path.insert(0, ROOT)
from youtube import search as S  # noqa: E402

PARSE_QUERY = [
    "", "   ", None, "\t\n",
    "Radiohead - Karma Police", "Radiohead -  Karma Police ", " - ", "Artist - ",
    "Artist – Track", "Artist — Track", "Artist − Track",
    "radiohead+karma police", "radiohead + karma police", "a+b", "a+b c", "+x", "x+",
    "karma police by radiohead", "Karma  Police   by   Radiohead",
    "Karma Police", "  Karma   Police  ", "a - b - c", "by radiohead", "x by ",
]

IS_URL = [
    "https://www.youtube.com/watch?v=abc", "http://example.com/a.mp3",
    "  https://x.y/z  ", "ftp://x", "youtube.com/x", "", None, "https:/x",
    "HTTPS://x.y",
]

IS_LOCAL_PATH = [
    "/home/u/a.mp3", "./x.wav", "../x.wav", "~/x.mp3", "C:/x.mp3", "FOO.WAV",
    "Radiohead Karma Police", "karma.txt", "file.mp3.zip", "", None, "   ",
    "  /tmp/a  ", "x.M4A", "https://youtube.com/x", "music.opus", "aif", ".flac",
]

VIDEO_ID_OF = [
    "https://www.youtube.com/watch?v=abc123",
    "https://youtube.com/watch?v=abc123&t=5",
    "https://youtu.be/abc123",
    "https://www.youtube.com/watch?v=",
    "https://www.youtube.com/watch",
    "https://soundcloud.com/a/b",
    "not a url",
    "",
]

NORMALIZE_URL = [
    "https://www.youtube.com/watch?v=abc", "http://x.y/z", "abc123", "", None,
]

FORMAT_DURATION = [None, 0, 253.9, 59.99, 60, 3600.5, 0.4]

FORMAT_VIEWS = [None, 0, 999, 1000, 12345, 1250000, 999999, 1000000]


def _run(fn, inputs):
    return [{"input": v, "output": fn(v)} for v in inputs]


def _parse_query_rows():
    rows = []
    for q in PARSE_QUERY:
        head, tail = S.parse_query(q)
        rows.append({"input": q, "output": [head, tail]})
    return rows


golden = {
    "parse_query": _parse_query_rows(),
    "is_url": _run(S.is_url, IS_URL),
    "is_local_path": _run(S.is_local_path, IS_LOCAL_PATH),
    "video_id_of": _run(S._video_id_of, VIDEO_ID_OF),
    "normalize_url": _run(S._normalize_url, NORMALIZE_URL),
    "format_duration": _run(S._format_duration, FORMAT_DURATION),
    "format_views": _run(S._format_views, FORMAT_VIEWS),
}

with open(OUT, "w", encoding="utf-8") as f:
    json.dump(golden, f, indent=2, ensure_ascii=True)
    f.write("\n")
print("wrote", OUT, {k: len(v) for k, v in golden.items()})
