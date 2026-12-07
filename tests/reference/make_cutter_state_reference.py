"""cutter command-state golden (oracle): Python `cutter/sample_cut_tool.py` `SampleCutter.run` dispatch
with the state commands `b`, `l`, `s`, `f`/`fff`, `r`-free, `set_verbose_enabled`/`set_verbose_disabled`.

Owned by oracle. Asked for by porter (cutter seam 9, next row: Set begin / length / step). Each case starts
from the same fixture state and feeds input lines through the real `run()` loop (input() patched), so the
golden is what Python does, including its silent ignores and its printed text.

Fixture state (set by this script, not by the audio decode): audio length 1000 ms, begin 0, step 4,
sample_length 240.0, verbose off, wav export off. pydub and automixer are stubbed: no state command touches them.

    python3 -I tests/reference/make_cutter_state_reference.py

Writes tests/reference/cutter_state_golden.json: a list of {input, output, state}. `output` is the exact
stdout of `run()` for those lines; `state` is begin (current_position), length (sample_length),
config_length (auto_mixer_config.sample_length), step, verbose (is_verbose_mode_enabled).
Tolerance: exact equality of every field, floats as Python repr. Never regenerate to match a Rust result.
"""
import ast
import builtins
import contextlib
import io
import json
import os
import sys
import types

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SRC = os.path.join(ROOT, "cutter", "sample_cut_tool.py")
OUT = os.path.join(ROOT, "tests", "reference", "cutter_state_golden.json")

AUDIO_MS = 1000


class _StubModule(types.ModuleType):
    def __getattr__(self, name):
        return types.SimpleNamespace()


for name in ("pydub", "pydub.effects", "pydub.playback", "pydub.utils", "automixer",
             "automixer.config", "automixer.iterators", "automixer.iterators.grid",
             "automixer.iterators.patterns", "automixer.runner", "automixer.utils"):
    sys.modules[name] = _StubModule(name)
sys.modules["pydub"].AudioSegment = object
for attr in ("AutoMixerConfig", "ChannelConfig", "format_stream_spec", "parse_stream_spec"):
    setattr(sys.modules["automixer.config"], attr, lambda *a, **k: None)
setattr(sys.modules["automixer.iterators.grid"], "euclidean", lambda *a, **k: None)
for attr in ("NAMED_PATTERNS", "PatternError", "describe", "resolve_pattern"):
    setattr(sys.modules["automixer.iterators.patterns"], attr, None)
setattr(sys.modules["automixer.runner"], "AutoMixerRunner", object)
for attr in ("calculate_step", "beat_interval", "mp3_export_kwargs"):
    setattr(sys.modules["automixer.utils"], attr, lambda *a, **k: None)

src = open(SRC, encoding="utf-8").read()
tree = ast.parse(src, SRC)
keep = [n for n in tree.body
        if (isinstance(n, ast.Assign) and any(getattr(t, "id", "") in ("TARGET_DBFS", "PEAK_DBFS", "NAME_MAX") for t in n.targets))
        or (isinstance(n, ast.ClassDef) and n.name == "SampleCutter")
        or (isinstance(n, ast.FunctionDef) and n.name in ("_clamp_file_name",))]
ns = {"os": os, "hashlib": __import__("hashlib"), "random": __import__("random"),
      "re": __import__("re"), "datetime": __import__("datetime"), "traceback": __import__("traceback"),
      "AudioSegment": object}
exec(compile(ast.Module(body=keep, type_ignores=[]), SRC, "exec"), ns)
SampleCutter = ns["SampleCutter"]


class _FakeAudio:
    def __len__(self):
        return AUDIO_MS


class _FakeConfig:
    sample_length = None
    is_verbose_mode_enabled = False


def _fixture_load(self, audio_file_path):
    # Replaces _load_audio (which decodes audio and calls show_help). Same attribute values every case.
    self.audio_file_path = audio_file_path
    self.audio = _FakeAudio()
    self.current_position = 0
    self.beats = []
    self.step = 4
    self.beat = 240.0
    self.sample_length = 240.0
    self.is_wav_export_enabled = False
    self.is_verbose_mode_enabled = False
    self.auto_mixer_config = _FakeConfig()
    self.auto_mixer_config.sample_length = self.sample_length


SampleCutter._load_audio = _fixture_load

CASES = [
    ["b 500"],
    ["b abc", "b 7x"],
    ["l 120"],
    ["l 120", "l /7"],
    ["l 120", "l *2"],
    ["l abc"],
    ["s 4", "f", "fff", "ff"],
    ["s 4", "b 990", "f", "f", "f"],
    ["s /3"],
    ["s *3", "f"],
    ["set_verbose_enabled"],
    ["set_verbose_enabled", "set_verbose_disabled"],
    ["zzz", "b 10"],
    ["b 20", "r", "b 30"],
    # Rewind (`r`) moves begin back by step per r and does not clamp: the state field is the check.
    ["b 20", "r"],
    ["b 20", "rr"],
    ["b 2", "rrrrr"],
    ["b 20", "r", "f"],
    ["b 20", "rx"],
    ["s 4", "b 20", "rr", "r"],
]


def _run(lines):
    feed = iter(lines)

    def fake_input(_prompt=""):
        try:
            return next(feed)
        except StopIteration:
            raise EOFError

    cutter = SampleCutter.__new__(SampleCutter)
    _fixture_load(cutter, "fixture.wav")
    cutter.destination_path = "samples"
    cutter._self_feed = False
    cutter.low_memory = False
    # The dispatch table __init__ builds, restricted to the state commands this golden drives.
    cutter.commands = {
        "set_verbose_enabled": cutter.set_verbose_enabled,
        "set_verbose_disabled": cutter.set_verbose_disabled,
        "b": cutter.set_beginning,
        "l": cutter.set_length,
        "s": cutter.set_step,
        "f": cutter.fast_forward,
        "r": cutter.rewind,
    }
    buf = io.StringIO()
    old = builtins.input
    builtins.input = fake_input
    try:
        with contextlib.redirect_stdout(buf):
            try:
                cutter.run()
            except EOFError:
                pass
    finally:
        builtins.input = old
    state = {
        "begin": cutter.current_position,
        "length": cutter.sample_length,
        "config_length": cutter.auto_mixer_config.sample_length,
        "step": cutter.step,
        "verbose": cutter.is_verbose_mode_enabled,
    }
    return buf.getvalue(), state


results = []
for lines in CASES:
    output, state = _run(lines)
    results.append({"input": lines, "output": output, "state": state})

text = json.dumps(results, indent=2, ensure_ascii=False) + "\n"
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write(text)
print(f"wrote {OUT} ({len(CASES)} cases)")
