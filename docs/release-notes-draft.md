# Release notes draft: what is new since rust-rc4

Draft for the owner to decide on. Nothing here is published or tagged. Each line names its evidence.

## New since rust-rc4

- **Grain log for every mode.** `--dump-grains` writes the cuts of `m q`, `m poly` and `m lib` as well as the rw
  grains (a57216f). Each line is `place_ms source_ms reversed`. A render with no grains writes an empty log (8d00c3a),
  and a rw log is no longer overwritten by the output step (e026aa9).
- **Reverse draws are recorded.** The `m lib` log records the real reverse draw (adb6049, d523bcc). The README and
  parity row 28 say what the log holds (b13af06, 605bf50).
- **Odd WAV headers decode.** A WAV with an odd-sized chunk before `data` (a pad byte the reader did not skip) now
  decodes (4025644).
- **Multichannel MP3 input.** More than two channels are downmixed to stereo with ffmpeg's gains, the normalised
  matrix (73d772e, dffdaa2).
- **Odd sources are tested.** 0- and 1-frame WAVs, an 8-bit WAV, ogg/vorbis, ogg/opus, m4a/AAC and a minute of
  silence render under the quantized and library mixers (1f54546, 0c5b13b). The 20-minute mono case renders in 25.7 s
  with 598 MB peak memory on the release build (measured by hand, not in CI).
- **`--list-inputs` on macOS and Windows** names the native input (ae6d68a). The Linux-only capture tests are gated
  off there (826dbe7). Not yet run on a Mac or Windows machine.
- **Oracle rows verified:** 59 (no-source crash record) and 75 (pattern-render goldens) (ed251a3, e66ad1a).

## What does not work yet

- **YouTube download** is not working in this build. It is a standing commitment (docs/rust-port.md); not re-tested
  for this draft.
- **Parity:** 16 of 141 rows in `docs/parity-matrix.md` are not verified (Uxn panel, Source/Bands/Run panels, several
  grind batches, release binaries per target). Row 76 (pattern-run output name) is an owner decision.
- **stretch (`lib_s`):** the librosa 0.11 complex rounding is matched (ba27c38), but the oracle still reports the
  fresh golden 5 LSB off (76e5ef1, 0171244). Open.
- **Frame count, settled as reference behaviour:** a 16000-frame source at 8000 Hz with `amc m q` writes 16992 frames
  (2.124 s). The Python reference (python-final 77cd1b0) gives the same ~124 ms tail past the 2.0 s end, in its
  11025 Hz units (057b3cb). Not a bug.
- **Cross-target builds:** the host lacks the C cross toolchain, so the musl, Windows and macOS checks are UNKNOWN
  locally. CI is the authority.

## Bot (not part of the release binary)

- The Telegram bot (@grainneukeln_bot) speaks English and Russian, by the sender's language setting.
- Video bitrate is sized to the length: a 5-minute video is about 40 MB at worst (471c65f). Measured: a 60-second
  clip is 3.9 MB; the 5-minute high-motion case is not yet measured.
