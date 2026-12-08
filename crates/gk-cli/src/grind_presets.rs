//! H-row grind presets, ported from `scripts/grinds/sasha_vnov_grind.sh` (the `PARAMS` table,
//! which the Python `mesh-grind-params.py sasha-vnov-b 25` generated). Data only: each entry is a
//! label and an amc line, the same tokens the CLI takes as positional `commands...`. The slicing
//! (ffmpeg in the shell) and the inbox path are NOT ported here.

/// `(label, tokens)` for the 25 renders. The tokens are what follows `amc` on the shell's `main.py ... amc $margs` of `sasha-vnov-b`. The label is the shell script's first column.
pub const SASHA_VNOV_B: &[(&str, &str)] = &[
    (
        "lib",
        "m lib lib sim lk 8 l 541 ss 1.62 s 1.0 w 4 c 500,15000 sw 50 d 54 seed 12650",
    ),
    (
        "lib",
        "m lib lib sim lk 4 l 120 ss 1.04 s 1.04 w 8 c 100,8000 rv 0.15 d 58 seed 75411",
    ),
    (
        "q",
        "m q pat aksak9 rot 11 l 157 ss 1.45 s 1.2 w 2 c 500,15000 sw 33 rv 0.3 d 41 seed 95853",
    ),
    (
        "poly",
        "m poly pr 5;4 l 182 ss 1.72 s 1.16 w 2 sw 50 d 46 seed 90495",
    ),
    (
        "q",
        "m q pat bell6 rot 0 l 383 ss 1.53 s 1.18 w 4 c 1,250 sw 66 rv 0.15 d 47 seed 13919",
    ),
    (
        "poly",
        "m poly pr 2;4 l 420 ss 1.12 s 1.19 w 2 c 300,12000 rv 0.15 d 59 seed 17465",
    ),
    (
        "lib",
        "m lib lib con lk 8 l 186 ss 0.62 s 0.75 w 2 c 40,2000 sw 66 rv 0.3 d 55 seed 31619",
    ),
    (
        "lib",
        "m lib lib sim lk 8 l 170 ss 0.65 s 1.3 w 2 c 80,4000 rv 0.15 d 41 seed 75156",
    ),
    (
        "lib",
        "m lib lib con lk 6 l 273 ss 0.9 s 0.94 w 4 c 200,6000 sw 50 rv 0.15 d 48 seed 77551",
    ),
    (
        "lib",
        "m lib lib sim lk 4 l 427 ss 0.93 s 1.27 w 2 c 500,15000 rv 0.3 d 59 seed 47508",
    ),
    (
        "q",
        "m q pat clave32 rot 4 l 240 ss 0.79 s 1.33 w 4 c 100,8000 d 49 seed 24204",
    ),
    (
        "q",
        "m q pat rumba32 rot 6 l 205 ss 1.49 s 1.13 w 8 c 80,4000 rv 0.15 d 57 seed 42777",
    ),
    (
        "q",
        "m q pat clave32 rot 6 l 260 ss 1.61 s 0.9 w 8 c 500,15000 d 56 seed 45483",
    ),
    (
        "poly",
        "m poly pr 3;4 l 545 ss 1.13 s 0.84 w 2 c 80,4000 sw 66 rv 0.3 d 54 seed 40479",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 551 ss 1.41 s 0.98 w 8 c 500,15000 rv 0.3 d 42 seed 78497",
    ),
    (
        "lib",
        "m lib lib con lk 4 l 476 ss 1.59 s 0.82 w 2 c 300,12000 sw 66 rv 0.3 d 59 seed 49817",
    ),
    (
        "q",
        "m q pat gnawa rot 3 l 179 ss 1.27 s 1.04 w 2 c 1,250 sw 66 d 42 seed 2314",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 107 ss 0.93 s 1.26 w 4 rv 0.3 d 51 seed 22393",
    ),
    (
        "lib",
        "m lib lib con lk 6 l 523 ss 0.93 s 1.22 w 4 c 200,6000 sw 50 rv 0.15 d 42 seed 86062",
    ),
    (
        "q",
        "m q pat clave32 rot 11 l 272 ss 1.29 s 0.76 w 2 c 500,15000 d 44 seed 21740",
    ),
    (
        "q",
        "m q pat aksak9 rot 4 l 377 ss 0.85 s 1.0 w 8 c 300,12000 d 41 seed 29977",
    ),
    (
        "q",
        "m q pat teental rot 1 l 508 ss 0.76 s 0.88 w 4 sw 66 d 56 seed 39766",
    ),
    (
        "lib",
        "m lib lib sim lk 4 l 270 ss 1.52 s 0.8 w 2 c 40,2000 sw 50 d 47 seed 3271",
    ),
    (
        "lib",
        "m lib lib sim lk 8 l 244 ss 1.18 s 1.15 w 8 sw 50 d 56 seed 23262",
    ),
    (
        "q",
        "m q pat rumba32 rot 0 l 131 ss 1.5 s 0.84 w 8 c 200,6000 sw 33 d 48 seed 98562",
    ),
];

/// `(label, tokens)` for `scripts/grinds/sasha_vnov_c_grind.sh` (25 rows), from the oracle golden `sasha_grind_presets_golden.json`.
pub const SASHA_VNOV_C: &[(&str, &str)] = &[
    (
        "lib",
        "m lib lib sim lk 6 l 472 ss 1.59 s 1.12 w 2 d 42 seed 96492",
    ),
    (
        "lib",
        "m lib lib con lk 10 l 278 ss 0.7 s 0.81 w 4 sw 66 d 41 seed 10164",
    ),
    (
        "lib",
        "m lib lib sim lk 4 l 528 ss 1.27 s 0.94 w 2 rv 0.15 d 45 seed 23469",
    ),
    (
        "lib",
        "m lib lib con lk 6 l 149 ss 1.13 s 1.19 w 8 d 46 seed 86870",
    ),
    (
        "poly",
        "m poly pr 5 l 158 ss 1.46 s 1.22 w 4 sw 50 d 40 seed 24714",
    ),
    (
        "poly",
        "m poly pr 2;3 l 303 ss 0.88 s 1.25 w 4 sw 66 rv 0.3 d 57 seed 66947",
    ),
    (
        "poly",
        "m poly pr 4;2 l 206 ss 0.89 s 0.8 w 2 rv 0.15 d 54 seed 61520",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 396 ss 1.02 s 1.34 w 8 sw 33 rv 0.15 d 55 seed 56771",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 491 ss 1.09 s 0.88 w 8 sw 66 d 49 seed 98230",
    ),
    (
        "lib",
        "m lib lib sim lk 8 l 438 ss 1.01 s 0.93 w 8 sw 66 d 41 seed 25690",
    ),
    (
        "lib",
        "m lib lib con lk 4 l 303 ss 0.8 s 1.12 w 4 d 51 seed 96298",
    ),
    (
        "q",
        "m q pat aksak9 rot 6 l 491 ss 1.01 s 1.24 w 8 rv 0.3 d 55 seed 66831",
    ),
    (
        "q",
        "m q pat bell6 rot 10 l 379 ss 1.27 s 1.26 w 2 sw 33 d 45 seed 86509",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 439 ss 1.55 s 0.85 w 8 rv 0.3 d 48 seed 88324",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 214 ss 1.02 s 0.87 w 2 sw 50 rv 0.15 d 46 seed 87416",
    ),
    (
        "lib",
        "m lib lib con lk 8 l 267 ss 1.5 s 1.2 w 4 sw 50 d 57 seed 35560",
    ),
    (
        "q",
        "m q pat rumba32 rot 10 l 329 ss 1.17 s 1.09 w 2 sw 33 d 42 seed 65662",
    ),
    (
        "lib",
        "m lib lib con lk 10 l 164 ss 0.78 s 1.2 w 2 d 46 seed 93429",
    ),
    (
        "q",
        "m q pat gnawa rot 3 l 416 ss 1.5 s 0.83 w 2 sw 66 rv 0.15 d 46 seed 57908",
    ),
    (
        "poly",
        "m poly pr 5;4 l 379 ss 1.0 s 1.25 w 2 sw 66 rv 0.3 d 42 seed 52538",
    ),
    (
        "poly",
        "m poly pr 4 l 274 ss 1.34 s 1.3 w 2 sw 33 rv 0.3 d 41 seed 55968",
    ),
    (
        "q",
        "m q pat khandachapu rot 2 l 145 ss 0.66 s 0.82 w 8 rv 0.3 d 43 seed 961",
    ),
    (
        "poly",
        "m poly pr 3 l 117 ss 1.06 s 0.83 w 8 d 53 seed 20931",
    ),
    (
        "lib",
        "m lib lib sim lk 6 l 260 ss 0.59 s 1.25 w 4 sw 33 d 48 seed 62204",
    ),
    (
        "q",
        "m q pat teental rot 3 l 298 ss 1.05 s 1.26 w 4 sw 50 d 44 seed 74161",
    ),
];

/// `(label, tokens)` for `scripts/grinds/sasha_dontbesad_grind.sh` (25 rows), from the oracle golden `sasha_grind_presets_golden.json`.
pub const SASHA_DONTBESAD: &[(&str, &str)] = &[
    (
        "q",
        "m q pat khandachapu rot 11 l 232 ss 0.73 s 0.78 w 4 sw 66 d 59 seed 39281",
    ),
    (
        "lib",
        "m lib lib con lk 10 l 370 ss 1.73 s 1.26 w 4 sw 33 rv 0.15 d 41 seed 79225",
    ),
    (
        "lib",
        "m lib lib con lk 6 l 225 ss 1.32 s 0.8 w 2 sw 66 d 59 seed 143",
    ),
    (
        "q",
        "m q pat jajinmori rot 10 l 325 ss 0.68 s 0.85 w 8 d 43 seed 60861",
    ),
    (
        "lib",
        "m lib lib con lk 4 l 101 ss 1.04 s 1.1 w 4 rv 0.3 d 46 seed 2216",
    ),
    (
        "lib",
        "m lib lib sim lk 8 l 342 ss 0.77 s 1.1 w 8 rv 0.15 d 44 seed 12670",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 390 ss 1.32 s 0.8 w 4 sw 66 rv 0.15 d 53 seed 89279",
    ),
    (
        "lib",
        "m lib lib sim lk 8 l 265 ss 0.61 s 1.12 w 4 sw 66 d 52 seed 30416",
    ),
    (
        "lib",
        "m lib lib sim lk 4 l 416 ss 0.79 s 0.82 w 2 d 50 seed 4204",
    ),
    (
        "lib",
        "m lib lib sim lk 4 l 498 ss 0.93 s 0.94 w 8 d 57 seed 72008",
    ),
    (
        "q",
        "m q ek 7 en 12 l 412 ss 1.2 s 0.99 w 8 sw 66 d 51 seed 87025",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 91 ss 1.02 s 1.25 w 4 sw 33 rv 0.15 d 52 seed 62795",
    ),
    (
        "lib",
        "m lib lib sim lk 6 l 96 ss 0.89 s 0.84 w 4 d 56 seed 71040",
    ),
    (
        "q",
        "m q pat jajinmori rot 10 l 483 ss 1.23 s 1.14 w 2 sw 50 d 56 seed 29570",
    ),
    (
        "lib",
        "m lib lib sim lk 6 l 359 ss 1.31 s 0.87 w 2 sw 50 d 56 seed 53924",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 358 ss 0.75 s 1.11 w 8 sw 33 rv 0.3 d 52 seed 49829",
    ),
    (
        "lib",
        "m lib lib con lk 8 l 346 ss 1.38 s 1.07 w 8 d 44 seed 87638",
    ),
    (
        "lib",
        "m lib lib sim lk 8 l 179 ss 1.62 s 0.92 w 2 rv 0.3 d 57 seed 49198",
    ),
    (
        "q",
        "m q pat bell6 rot 8 l 432 ss 1.45 s 0.82 w 4 sw 33 d 41 seed 36327",
    ),
    (
        "q",
        "m q pat rumba32 rot 1 l 408 ss 0.95 s 1.27 w 4 sw 66 d 54 seed 56560",
    ),
    (
        "lib",
        "m lib lib con lk 4 l 291 ss 1.28 s 0.97 w 2 sw 66 rv 0.15 d 56 seed 23300",
    ),
    (
        "lib",
        "m lib lib sim lk 6 l 221 ss 1.46 s 0.9 w 8 rv 0.3 d 56 seed 69544",
    ),
    (
        "poly",
        "m poly pr 3;2 l 544 ss 1.26 s 1.28 w 8 rv 0.15 d 57 seed 35603",
    ),
    (
        "lib",
        "m lib lib sim lk 6 l 242 ss 1.02 s 1.32 w 8 sw 33 d 57 seed 50027",
    ),
    (
        "lib",
        "m lib lib con lk 6 l 153 ss 0.93 s 0.92 w 8 d 53 seed 49757",
    ),
];

/// `(slug, source, tokens)` for `scripts/grinds/gong_grind.sh` (15 recipes), from the oracle golden. The source is the basename the golden names.
pub const GONG: &[(&str, &str, &str)] = &[
    ("besakih-colotomic", "gonggede-besakih", "m q pat colotomic env 16 s 0.95 seed 901"),
    ("pura-colo-rot8", "gonggede-pura", "m q pat colotomic rot 8 ss 1.1 s 0.92 seed 902"),
    ("javanese-colotomic", "javanese-bronze", "m q pat colotomic snap env 14 seed 903"),
    ("kulintang-colotomic", "kulintang-chime", "m q pat colotomic snap ss 1.15 seed 904"),
    ("kulintangph-binalig", "kulintang-ph", "m q pat xx.xx.x. cyc 2 acc 0,-13,-13,-6,-13,-13 c 300,14000 seed 905"),
    ("hsaingwaing-siwa", "hsaingwaing", "m q pat xxxxxxxx cyc 4 acc 0,-12,-6,-12,-3,-12,-6,-12 snap seed 906"),
    ("natpwe-siwa-rot4", "natpwe-kyiwaing", "m q pat xxxxxxxx cyc 4 rot 4 acc 0,-12,-6,-12,-3,-12,-6,-12 ss 1.2 seed 907"),
    ("vietnam-hocket", "vietnam-gong", "m q pat xx.xx. cyc 2 acc 0,-10,-5 snap seed 908"),
    ("bidayuh-hocket-rot2", "bidayuh-gongs", "m q pat xx.xx. cyc 2 rot 2 acc 0,-10,-5 s 0.9 env 18 seed 909"),
    ("besakih-slow-r8", "gonggede-besakih", "m q pat colotomic rot 8 s 0.75 ss 0.7 rv 0.35 env 22 seed 921"),
    ("kulintang-aksak9", "kulintang-chime", "m q pat aksak9 snap sw 58 seed 922"),
    ("hsaingwaing-jaji", "hsaingwaing", "m q pat jajinmori snap s 0.88 env 16 seed 923"),
    ("graft-bali-x-burma", "gonggede-besakih", "m q pat colotomic src2 downloads/ethnic/gong/full/hsaingwaing.wav c 1,900;2:900,14000 snap seed 931"),
    ("graft-kulintang-x-viet", "kulintang-chime", "m q pat colotomic src2 downloads/ethnic/gong/full/vietnam-gong.wav c 1,800;2:800,13000 seed 932"),
    ("graft-java-x-bidayuh", "javanese-bronze", "m q pat colotomic src2 downloads/ethnic/gong/full/bidayuh-gongs.wav c 2:1,700;700,12000 s 0.9 seed 933"),
];

/// `scripts/grinds/gong_closed_loop.sh`: each source is one closed-loop run of `TICKS` renders at `STRIDE`, and its
/// `--uxn-start` continues the walk of the previous source (`i * TICKS * STRIDE`). The CLI flags are
/// `--uxn-ctrl --uxn-feedback --uxn-ticks 3 --uxn-stride 461 --uxn-start <start>`. Derived from the script; the oracle
/// golden for these runs is not written yet.
pub const GONG_CLOSED_LOOP_TICKS: i64 = 3;
pub const GONG_CLOSED_LOOP_STRIDE: i64 = 461;
/// `(source basename, --uxn-start)` in the script's order.
pub const GONG_CLOSED_LOOP: &[(&str, i64)] = &[
    ("gonggede-besakih", 0),
    ("kulintang-chime", 1383),
    ("hsaingwaing", 2766),
    ("vietnam-gong", 4149),
    ("bidayuh-gongs", 5532),
    ("javanese-bronze", 6915),
];

/// `(slug, source, tokens)` for `scripts/grinds/ethnic_grind.sh` (21 recipes), from the oracle golden. The source is the basename the golden names.
pub const ETHNIC: &[(&str, &str, &str)] = &[
    (
        "djembe-bembe",
        "djembe",
        "m q pat bembe snap rv 0.15 s 0.95 env 10 seed 101",
    ),
    (
        "sabar-tresillo",
        "sabar",
        "m q pat tresillo cyc 2 sw 58 acc 0,-7,-4 snap seed 102",
    ),
    (
        "balafon-bell6",
        "balafon",
        "m q pat bell6 c 300,12000 ss 1.15 seed 103",
    ),
    (
        "mbira-bembe-rot4",
        "mbira",
        "m q pat bembe rot 4 ss 0.9 s 0.92 env 14 seed 104",
    ),
    (
        "qraqeb-gnawa",
        "qraqeb",
        "m q pat gnawa snap rv 0.1 seed 105",
    ),
    (
        "kebero-bell6",
        "kebero",
        "m q pat bell6 sw 66 snap s 0.9 seed 106",
    ),
    (
        "tabla-teental",
        "tabla",
        "m q pat teental snap env 12 seed 107",
    ),
    (
        "taiko-tresillo",
        "taiko",
        "m q pat tresillo cyc 2 rv 0.3 s 0.88 ss 0.85 seed 108",
    ),
    (
        "janggu-jajinmori",
        "janggu",
        "m q pat jajinmori snap seed 109",
    ),
    (
        "kendang-colotomic",
        "kendang",
        "m q pat colotomic c 400,13000 ss 1.1 env 12 seed 110",
    ),
    (
        "gamelan-colo-rot8",
        "gamelan",
        "m q pat colotomic rot 8 env 16 s 0.95 seed 111",
    ),
    ("doira-aksak9", "doira", "m q pat aksak9 snap sw 0 seed 112"),
    (
        "paigu-aksak7",
        "paigu",
        "m q pat aksak7 snap ss 1.2 seed 113",
    ),
    (
        "djembe-bell-r6-slow",
        "djembe",
        "m q pat bembe rot 6 s 0.75 ss 0.7 rv 0.35 env 20 seed 201",
    ),
    (
        "tabla-clave32",
        "tabla",
        "m q pat clave32 snap acc 0,-10,-6,-10 s 0.9 seed 202",
    ),
    (
        "qraqeb-aksak5",
        "qraqeb",
        "m q pat aksak5 sw 62 ss 1.3 seed 203",
    ),
    (
        "mbira-khandachapu",
        "mbira",
        "m q pat khandachapu snap s 0.85 env 18 seed 204",
    ),
    (
        "graft-tabla-x-djembe",
        "tabla",
        "m q pat teental src2 downloads/ethnic/clips/djembe.wav c 1,600;2:600,13000 snap seed 301",
    ),
    (
        "graft-gamelan-x-qraqeb",
        "gamelan",
        "m q pat colotomic src2 downloads/ethnic/clips/qraqeb.wav c 1,900;2:900,14000 seed 302",
    ),
    (
        "graft-mbira-x-taiko",
        "mbira",
        "m q pat bembe src2 downloads/ethnic/clips/taiko.wav c 2:1,700;700,12000 s 0.9 seed 303",
    ),
    (
        "graft-doira-x-balafon",
        "doira",
        "m q pat aksak9 src2 downloads/ethnic/clips/balafon.wav c 1,800;2:800,13000 snap seed 304",
    ),
];

/// `(tokens, caption, feed_ms)` for `scripts/grinds/obscura_grind.sh` (20 treatments), from the oracle golden.
pub const OBSCURA_GRIND: &[(&str, &str, i64)] = &[
    (
        "m q pat ..x. cyc 4 acc 0,-12,-3,-12 s 0.85 ss 0.9 env 14 seed 801",
        "ONE DROP · accent on 3, 1 and 4 ducked · s0.85 ss0.9",
        48000,
    ),
    (
        "m q pat x.x.x.x. cyc 4 snap s 1.0 ss 0.85 seed 802",
        "STEPPERS · four-on-floor, snapped · ss0.85",
        46000,
    ),
    (
        "m q pat .x.x cyc 2 sw 62 fg -9 seed 803",
        "SKANK · offbeat only, swung 62, quiet fill",
        46000,
    ),
    (
        "m q pat ..x. cyc 4 rot 2 acc 0,-14,-2,-14 snap s 0.8 seed 804",
        "ONE DROP rotated · half-time grid s0.8",
        44000,
    ),
    (
        "m q pat x..x..x. cyc 4 acc 0,-12,-12,-4,-12,-12,-6,-12 seed 805",
        "3-3-2 dub bassline cycle",
        46000,
    ),
    (
        "m q ek 3 en 8 c 1,180;180,14000 s 0.9 ss 0.8 env 16 seed 806",
        "BAND SPLIT · sub <180Hz vs top · E(3,8) s0.9 ss0.8",
        44000,
    ),
    (
        "m q pat ..x. cyc 4 c 1,120;120,700;700,16000 snap seed 807",
        "THREE BANDS · sub / body / air on a one-drop",
        42000,
    ),
    (
        "m poly pr 4:1-200;3:200-16000 seed 808",
        "POLY BAND · 4-stream sub against 3-stream top",
        40000,
    ),
    (
        "m q ek 5 en 8 c 2000,16000 fg -14 s 1.1 seed 809",
        "TOP ONLY · >2kHz skank+hats, bass gone",
        44000,
    ),
    (
        "m q ek 2 en 8 c 1,300 s 0.75 ss 0.9 env 20 seed 810",
        "SUB ONLY · <300Hz, sparse E(2,8), slow",
        40000,
    ),
    (
        "m q pat ..x. cyc 4 rv 0.45 env 22 s 0.8 ss 0.7 seed 811",
        "TAPE ECHO · 45% reversed grains, long taper",
        36000,
    ),
    (
        "m rw rv 0.7 env 26 ss 0.75 tl 40 seed 812",
        "SPRING CHAMBER · 70% reverse drift, bounded 40s",
        36000,
    ),
    (
        "m q ek 4 en 16 rv 0.3 env 18 nofill snap seed 813",
        "DUB SPACE · pure grid, silent rests, 30% reverse",
        46000,
    ),
    (
        "m lib con lk 6 rv 0.5 env 24 ss 0.8 seed 814",
        "REVERSE LIBRARY · contrast clusters, half reversed",
        38000,
    ),
    (
        "m poly pr 3;2 s 1.5 ss 0.6 seed 815",
        "SLOW SAMPLE FAST GRID · poly 3-vs-2 · s1.5 ss0.6",
        30000,
    ),
    (
        "m q ek 7 en 16 snap s 1.3 ss 0.65 seed 816",
        "DENSE E(7,16) rushed grid, dragged sample",
        32000,
    ),
    (
        "m rw s 0.9 ss 1.4 tl 45 seed 817",
        "OPPOSITE · fast sample slow grid · ss1.4, bounded",
        45000,
    ),
    (
        "m lib sim lk 7 l 3 seed 818",
        "HYPNOTIC · similarity clusters k7, long grains l3",
        40000,
    ),
    (
        "m q ek 9 en 16 sw 66 fg -3 seed 819",
        "SHUFFLE 2:1 · dense, loud fill (-3dB)",
        44000,
    ),
    (
        "m poly pr 5;4 l 2 s 1.2 seed 820",
        "PHASE · 5-against-4, short grains, s1.2",
        36000,
    ),
];

/// `(tokens, caption)` for `scripts/grinds/sc_obscura_grind.sh` (20 treatments), from the oracle golden.
pub const SC_OBSCURA_GRIND: &[(&str, &str)] = &[
    (
        "m q ek 3 en 8 s 1.5 ss 0.7",
        "slow-sample fast-grid · E(3,8) tresillo · s1.5 ss0.7",
    ),
    (
        "m q pat clave32 s 1.35 ss 0.72 snap",
        "son clave 3-2 + snap · s1.35 ss0.72",
    ),
    (
        "m rw ss 0.55 env 22 tl src",
        "rw · half-speed sample, long taper — dub smear",
    ),
    (
        "m poly pr 3;2 s 1.6 ss 0.6",
        "poly 3-vs-2 · slow-sample fast-grid s1.6 ss0.6",
    ),
    (
        "m lib con lk 6 s 1.4 ss 0.75 l 2",
        "lib contrast k6 · s1.4 ss0.75 l2",
    ),
    (
        "m q pat bembe s 1.2 fg -4",
        "bembe 7-stroke bell 12/8 · loud fill -4dB",
    ),
    (
        "m rw sw 66 s 1.4 ss 0.65 rv 0.35 tl src",
        "rw · 2:1 shuffle · 35% grains reversed",
    ),
    (
        "m q pat teental l 3 ss 0.8",
        "tintal 16-matra theka · long grains l3, slow sample",
    ),
    (
        "m poly pr 5;4 s 1.8 ss 0.6 l 2",
        "poly 5-vs-4 extreme · s1.8 ss0.6 short grains",
    ),
    (
        "m q ek 7 en 16 snap nofill",
        "E(7,16) dense · PURE GRID, silent rests (nofill)",
    ),
    (
        "m lib sim lk 7 env 30",
        "lib similarity k7 · 30% taper — hypnotic in-cluster",
    ),
    (
        "m q pat aksak9 s 1.15",
        "9/8 aksak (2+2+2+3) limping meter · s1.15",
    ),
    (
        "m rw s 0.8 ss 1.35 tl src",
        "OPPOSITE pairing · fast-sample slow-grid s0.8 ss1.35",
    ),
    (
        "m q pat gnawa cyc 4 s 1.3 ss 0.7",
        "qraqeb 12/8 accent stream · s1.3 ss0.7",
    ),
    (
        "m poly pr 3:1-1200;2:5000-16000",
        "poly 3-vs-2 SPLIT · low band vs high band",
    ),
    (
        "m q pat maqsum snap sw 60 fg -12",
        "maqsum DUM/tak · snap+swing60 · quiet fill -12dB",
    ),
    (
        "m lib con lk 4 rv 0.5 l 2",
        "lib contrast k4 · HALF the grains reversed · l2",
    ),
    (
        "m q pat jhaptal rot 3 ss 0.6",
        "jhaptal 10-matra ROTATED by 3 · slow sample ss0.6",
    ),
    (
        "m rw c 1,900;2500,12000 env 15 tl src",
        "rw two-band split (sub-bass vs air) · taper 15",
    ),
    (
        "m q pat colotomic s 1.45 ss 0.68 snap",
        "Javanese colotomic gong punctuation · s1.45 ss0.68",
    ),
];

/// `(start_s, len_s)` for `scripts/grinds/yyCZ_closed_loop.sh` (8 segments), from the oracle golden.
pub const YYCZ_SEGMENTS: &[(i64, i64)] = &[
    (4, 60),
    (50, 95),
    (120, 75),
    (160, 130),
    (215, 65),
    (250, 110),
    (300, 85),
    (330, 64),
];

/// `(tick, line)` for `scripts/grinds/yyCZ_full_closed_loop.sh` (25 recipes, open loop), from the oracle golden.
pub const YYCZ_FULL_RECIPES: &[(i64, &str)] = &[
    (
        0,
        "l 150 w 2 s 0.5 c 0,0;1000,15000 ss 0.7 m q ek 3 en 8 fg -3",
    ),
    (
        461,
        "l 600 w 16 s 0.5 c 0,2000;6000,16000 ss 1.0 m poly pr 5;4;3",
    ),
    (
        922,
        "l 1400 w 9 s 0.8 c 0,200;1200,6000 ss 2.4 m lib con lk 8",
    ),
    (
        1383,
        "l 2000 w 5 s 1.25 c 0,80;300,2500 ss 1.0 m lib sim lk 5",
    ),
    (
        1844,
        "l 150 w 5 s 2.0 c 0,0;1000,15000 ss 2.4 m poly pr 3;2",
    ),
    (
        2305,
        "l 600 w 2 s 0.5 c 0,0;1000,15000 ss 1.0 m q ek 7 en 16 snap sw 66",
    ),
    (
        2766,
        "l 1400 w 16 s 0.5 c 0,2000;6000,16000 ss 1.5 m poly pr 3:1-900;2:4000-16000",
    ),
    (
        3227,
        "l 2000 w 9 s 0.8 c 0,200;1200,6000 ss 0.7 m poly pr 5;4;3",
    ),
    (
        3688,
        "l 150 w 9 s 1.25 c 0,80;300,2500 ss 1.5 m q ek 3 en 8 fg -3",
    ),
    (
        4149,
        "l 600 w 5 s 2.0 c 0,0;1000,15000 ss 0.7 m lib con lk 8",
    ),
    (
        4610,
        "l 1400 w 2 s 0.5 c 0,0;1000,15000 ss 1.5 m poly pr 3;2",
    ),
    (
        5071,
        "l 2000 w 16 s 0.5 c 0,2000;6000,16000 ss 2.4 m lib sim lk 5",
    ),
    (
        5532,
        "l 150 w 16 s 0.8 c 0,200;1200,6000 ss 1.0 m lib sim lk 5",
    ),
    (
        5993,
        "l 600 w 9 s 1.25 c 0,80;300,2500 ss 2.4 m q ek 7 en 16 snap sw 66",
    ),
    (
        6454,
        "l 1400 w 5 s 2.0 c 0,0;1000,15000 ss 1.0 m q ek 3 en 8 fg -3",
    ),
    (
        6915,
        "l 2000 w 2 s 0.5 c 0,0;1000,15000 ss 2.4 m poly pr 5;4;3",
    ),
    (
        7376,
        "l 150 w 2 s 0.8 c 0,2000;6000,16000 ss 0.7 m poly pr 5;4;3",
    ),
    (
        7837,
        "l 600 w 16 s 0.8 c 0,200;1200,6000 ss 1.5 m lib con lk 8",
    ),
    (
        8298,
        "l 1400 w 9 s 1.25 c 0,80;300,2500 ss 0.7 m lib sim lk 5",
    ),
    (
        8759,
        "l 2000 w 5 s 2.0 c 0,0;1000,15000 ss 1.5 m q ek 7 en 16 snap sw 66",
    ),
    (
        9220,
        "l 150 w 5 s 0.5 c 0,0;1000,15000 ss 0.7 m q ek 7 en 16 snap sw 66",
    ),
    (
        9681,
        "l 600 w 2 s 0.8 c 0,2000;6000,16000 ss 1.0 m poly pr 3:1-900;2:4000-16000",
    ),
    (
        10142,
        "l 1400 w 16 s 0.8 c 0,200;1200,6000 ss 2.4 m q ek 3 en 8 fg -3",
    ),
    (
        10603,
        "l 2000 w 9 s 1.25 c 0,80;300,2500 ss 1.0 m lib con lk 8",
    ),
    (
        11064,
        "l 150 w 9 s 2.0 c 0,0;1000,15000 ss 2.4 m poly pr 5;4;3",
    ),
];

/// Parity row 183 (World grind): the tradition-to-pattern pairing that `world_grind.sh` reads from
/// `world_harvest.py --patterns`, in the oracle's order (golden: `tests/reference/world_pattern_table_golden.tsv`).
pub const WORLD_PATTERN_TABLE: &[(&str, &str)] = &[
    ("gnawa", "gnawa"),
    ("kora", "bembe"),
    ("mbira", "bembe"),
    ("highlife", "shiko"),
    ("soukous", "soukous"),
    ("ethiopian", "bell6"),
    ("taarab", "maqsum"),
    ("qawwali", "keherwa"),
    ("oud", "maqsum"),
    ("persian", "sheshohasht"),
    ("throatsinging", "aksak5"),
    ("shashmaqam", "aksak9"),
    ("gamelan", "colotomic"),
    ("hindustani", "teental"),
    ("carnatic", "adi"),
    ("koto", "jajinmori"),
    ("gagaku", "colotomic"),
    ("pansori", "jajinmori"),
    ("flamenco", "buleria"),
    ("fado", "habanera"),
    ("rebetiko", "aksak9"),
    ("balkan", "aksak7"),
    ("klezmer", "freylekhs"),
    ("balalaika", "polka2"),
    ("bagpipe", "reel"),
    ("irish", "jig"),
    ("polska", "polska"),
    ("joik", "euclid"),
    ("georgian", "aksak5"),
    ("tarantella", "tarantella"),
    ("csardas", "polka2"),
    ("tango", "habanera"),
    ("samba", "surdo"),
    ("maracatu", "surdo"),
    ("son", "clave23"),
    ("calypso", "cinquillo"),
    ("mariachi", "sesquialtera"),
    ("andean", "huayno"),
    ("cajun", "reel"),
    ("hula", "euclid"),
    ("yodel", "waltz3"),
];

/// One mix of `yt15_grind.sh` (parity row 182, YouTube batches): the feed cut and the `amc` arguments the
/// script derives from its loop index `i` (1-based). `start`/`len` are milliseconds into the 266000 ms track;
/// `ss` and `s` are the two-decimal values the script prints through awk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Yt15Mix {
    pub start_ms: i64,
    pub len_ms: i64,
    pub l: i64,
    pub ss: f64,
    pub s: f64,
}

/// One row of `downloads/world/MANIFEST.jsonl`, with the fields `world_grind.sh` reads.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldClip {
    pub slug: String,
    pub tradition: String,
    /// The grid as it was at harvest time (the manifest's `pattern` column).
    pub harvest_pattern: String,
    pub quarantined: bool,
    pub speech_verdict: Option<String>,
}

/// What `world_grind.sh` does with one manifest row before rendering it.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldPlan {
    /// Excluded by declaration: `quarantined` is set, or the measured `speech_verdict` is `speech`.
    Excluded { slug: String },
    /// Rendered with this amc line (seed appended), on the current pairing or the harvest-time fallback.
    Grind {
        slug: String,
        pattern: String,
        amc: String,
    },
}

/// The POSIX `cksum` CRC of `bytes`, as the shell's `cksum` prints it (the seed of each grind).
pub fn posix_cksum(bytes: &[u8]) -> u32 {
    fn table() -> [u32; 256] {
        let mut t = [0u32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut c = (i as u32) << 24;
            for _ in 0..8 {
                c = if c & 0x8000_0000 != 0 {
                    (c << 1) ^ 0x04C1_1DB7
                } else {
                    c << 1
                };
            }
            *slot = c;
        }
        t
    }
    let t = table();
    let mut crc: u32 = 0;
    let feed = |crc: &mut u32, b: u8| {
        *crc = (*crc << 8) ^ t[(((*crc >> 24) as u8) ^ b) as usize];
    };
    for &b in bytes {
        feed(&mut crc, b);
    }
    let mut len = bytes.len() as u64;
    while len != 0 {
        feed(&mut crc, (len & 0xff) as u8);
        len >>= 8;
    }
    !crc
}

/// The per-clip decision of `world_grind.sh`: exclude by declaration; otherwise take the CURRENT
/// pairing for the tradition (`WORLD_PATTERN_TABLE`), falling back to the harvest-time grid only when the
/// tradition is not in the table. `euclid` names no `pat` at all, as in the shell.
pub fn world_plan(clip: &WorldClip, table: &[(&str, &str)]) -> WorldPlan {
    if clip.quarantined || clip.speech_verdict.as_deref() == Some("speech") {
        return WorldPlan::Excluded {
            slug: clip.slug.clone(),
        };
    }
    let pattern = table
        .iter()
        .find(|(t, _)| *t == clip.tradition)
        .map(|(_, p)| (*p).to_string())
        .unwrap_or_else(|| clip.harvest_pattern.clone());
    let base = if pattern == "euclid" {
        "m q snap s 0.95 env 12".to_string()
    } else {
        format!("m q pat {pattern} snap s 0.95 env 12")
    };
    let seed = posix_cksum(clip.slug.as_bytes()) % 9000 + 1000;
    WorldPlan::Grind {
        slug: clip.slug.clone(),
        pattern,
        amc: format!("{base} seed {seed}"),
    }
}

/// `yt15_grind.sh` track length in milliseconds (`DUR=266000`).
pub const YT15_DUR_MS: i64 = 266_000;

/// The arithmetic of `yt15_grind.sh` for mix `i` (1..=15). Same integer arithmetic as the shell,
/// including the end clamp to the track length.
pub fn yt15_mix(i: i64) -> Yt15Mix {
    let mut start = (i - 1) * 15_000 + 2_000;
    let len = 38_000 + (i % 5) * 4_000;
    let mut end = start + len;
    if end > YT15_DUR_MS {
        end = YT15_DUR_MS;
        start = end - len;
    }
    Yt15Mix {
        start_ms: start,
        len_ms: len,
        l: 300 + i * 60,
        ss: 0.85 + 0.03 * i as f64,
        s: 0.90 + 0.02 * (i % 6) as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shape only. The amc grammar is still M1 (`parse_amc_line` rejects `lk`, `sim`, `lib`,
    /// `pr` in the rows above), so these lines cannot run on the Rust CLI yet. The
    /// parity-matrix grammar rows gate that, not this table.
    #[test]
    fn sasha_vnov_table_is_the_25_python_rows_with_seeds() {
        assert_eq!(SASHA_VNOV_B.len(), 25);
        for (label, line) in SASHA_VNOV_B {
            assert!(matches!(*label, "lib" | "q" | "poly"), "{label}");
            assert!(line.split(' ').any(|t| t == "seed"), "{line} has no seed");
        }
    }
}

#[cfg(test)]
mod yt15_tests {
    use super::*;

    #[test]
    fn yt15_first_and_last_mix_match_the_shell_arithmetic() {
        // i=1: start=2000 len=42000 (1%5=1), L=360, ss=0.88, s=0.92.
        let first = yt15_mix(1);
        assert_eq!(
            (first.start_ms, first.len_ms, first.l),
            (2_000, 42_000, 360)
        );
        assert!((first.ss - 0.88).abs() < 1e-9 && (first.s - 0.92).abs() < 1e-9);
        // i=15: start=212000 len=38000 (15%5=0), L=1200, ss=1.30, s=0.92 (15%6=3 -> 0.96).
        let last = yt15_mix(15);
        assert_eq!(
            (last.start_ms, last.len_ms, last.l),
            (212_000, 38_000, 1_200)
        );
        assert!((last.ss - 1.30).abs() < 1e-9 && (last.s - 0.96).abs() < 1e-9);
    }

    #[test]
    fn every_yt15_feed_lies_inside_the_track() {
        for i in 1..=15 {
            let m = yt15_mix(i);
            assert!(
                m.start_ms >= 0 && m.start_ms + m.len_ms <= YT15_DUR_MS,
                "mix {i}"
            );
        }
    }
}
