//! QCELP (PureVoice) decoder from ffmpeg 6.1.1 libavcodec/qcelpdec.c and qcelpdata.h,
//! as the AIFF-C `Qclp` tag feeds it: 160 samples per packet, mono, float output.
//!
//! C arithmetic is mirrored including its float/double promotions: double literals in an
//! expression promote float operands to double before the result is stored in a float.

// The loops mirror ffmpeg's pointer/index arithmetic step for step; iterator rewrites would
// obscure the correspondence and risk changing evaluation order.
#![allow(clippy::needless_range_loop)]

const QCELP_HAMMSINC_TABLE: [f32; 4] = [-0.006822, 0.041249, -0.143459, 0.588863];

const QCELP_LSP_SPREAD_FACTOR: f64 = 0.02;
const QCELP_LSP_OCTAVE_PREDICTOR: f64 = 29.0 / 32.0;
const QCELP_SQRT1887: f64 = 1.373681186;
const QCELP_BANDWIDTH_EXPANSION_COEFF: f64 = 0.9883;

const QCELP_RND_FIR_COEFS: [f64; 11] = [
    -1.344519e-1,
    1.735384e-2,
    -6.905826e-2,
    2.434368e-2,
    -8.210701e-2,
    3.041388e-2,
    -9.251384e-2,
    3.501983e-2,
    -9.918777e-2,
    3.749518e-2,
    8.985137e-1,
];

const QCELP_G12GA: [f32; 61] = [
    1.0 / 8192.0,
    1.125 / 8192.0,
    1.25 / 8192.0,
    1.375 / 8192.0,
    1.625 / 8192.0,
    1.75 / 8192.0,
    2.0 / 8192.0,
    2.25 / 8192.0,
    2.5 / 8192.0,
    2.875 / 8192.0,
    3.125 / 8192.0,
    3.5 / 8192.0,
    4.0 / 8192.0,
    4.5 / 8192.0,
    5.0 / 8192.0,
    5.625 / 8192.0,
    6.25 / 8192.0,
    7.125 / 8192.0,
    8.0 / 8192.0,
    8.875 / 8192.0,
    10.0 / 8192.0,
    11.25 / 8192.0,
    12.625 / 8192.0,
    14.125 / 8192.0,
    15.875 / 8192.0,
    17.75 / 8192.0,
    20.0 / 8192.0,
    22.375 / 8192.0,
    25.125 / 8192.0,
    28.125 / 8192.0,
    31.625 / 8192.0,
    35.5 / 8192.0,
    39.75 / 8192.0,
    44.625 / 8192.0,
    50.125 / 8192.0,
    56.25 / 8192.0,
    63.125 / 8192.0,
    70.75 / 8192.0,
    79.375 / 8192.0,
    89.125 / 8192.0,
    100.0 / 8192.0,
    112.25 / 8192.0,
    125.875 / 8192.0,
    141.25 / 8192.0,
    158.5 / 8192.0,
    177.875 / 8192.0,
    199.5 / 8192.0,
    223.875 / 8192.0,
    251.25 / 8192.0,
    281.875 / 8192.0,
    316.25 / 8192.0,
    354.875 / 8192.0,
    398.125 / 8192.0,
    446.625 / 8192.0,
    501.125 / 8192.0,
    562.375 / 8192.0,
    631.0 / 8192.0,
    708.0 / 8192.0,
    794.375 / 8192.0,
    891.25 / 8192.0,
    1000.0 / 8192.0,
];

const QCELP_RATE_FULL_CODEBOOK: [i16; 128] = [
    10, -65, -59, 12, 110, 34, -134, 157, 104, -84, -34, -115, 23, -101, 3, 45, -101, -16, -59, 28,
    -45, 134, -67, 22, 61, -29, 226, -26, -55, -179, 157, -51, -220, -93, -37, 60, 118, 74, -48,
    -95, -181, 111, 36, -52, -215, 78, -112, 39, -17, -47, -223, 19, 12, -98, -142, 130, 54, -127,
    21, -12, 39, -48, 12, 128, 6, -167, 82, -102, -79, 55, -44, 48, -20, -53, 8, -61, 11, -70,
    -157, -168, 20, -56, -74, 78, 33, -63, -173, -2, -75, -53, -146, 77, 66, -29, 9, -75, 65, 119,
    -43, 76, 233, 98, 125, -156, -27, 78, -9, 170, 176, 143, -148, -7, 27, -136, 5, 27, 18, 139,
    204, 7, -184, -197, 52, -3, 78, -189, 8, -65,
];

const QCELP_RATE_HALF_CODEBOOK: [i8; 128] = [
    0, -4, 0, -3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -3, -2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 5, 0, 0, 0, 0, 0, 0, 4, 0, 0, 3, 2, 0, 3, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3,
    0, 0, -3, 3, 0, 0, -2, 0, 3, 0, 0, 0, 0, 0, 0, 0, -5, 0, 0, 0, 0, 3, 0, 0, 0, 3, 0, 0, 0, 0, 0,
    0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 6, -3, -4, 0, -3, -3, 3, -3, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0,
];

const QCELP_LSPVQ1: [[i16; 2]; 64] = [
    [327, 118],
    [919, 111],
    [427, 440],
    [1327, 185],
    [469, 50],
    [1272, 91],
    [892, 59],
    [1771, 193],
    [222, 158],
    [1100, 127],
    [827, 55],
    [978, 791],
    [665, 47],
    [700, 1401],
    [670, 859],
    [1913, 1048],
    [471, 215],
    [1046, 125],
    [645, 298],
    [1599, 160],
    [593, 39],
    [1187, 462],
    [749, 341],
    [1520, 511],
    [290, 792],
    [909, 362],
    [753, 81],
    [1111, 1058],
    [519, 253],
    [828, 839],
    [685, 541],
    [1421, 1258],
    [386, 130],
    [962, 119],
    [542, 387],
    [1431, 185],
    [526, 51],
    [1175, 260],
    [831, 167],
    [1728, 510],
    [273, 437],
    [1172, 113],
    [771, 144],
    [1122, 751],
    [619, 119],
    [492, 1276],
    [658, 695],
    [1882, 615],
    [415, 200],
    [1018, 88],
    [681, 339],
    [1436, 325],
    [555, 122],
    [1042, 485],
    [826, 345],
    [1374, 743],
    [383, 1018],
    [1005, 358],
    [704, 86],
    [1301, 586],
    [597, 241],
    [832, 621],
    [555, 573],
    [1504, 839],
];

const QCELP_LSPVQ2: [[i16; 2]; 128] = [
    [255, 293],
    [904, 219],
    [151, 1211],
    [1447, 498],
    [470, 253],
    [1559, 177],
    [1547, 994],
    [2394, 242],
    [91, 813],
    [857, 590],
    [934, 1326],
    [1889, 282],
    [813, 472],
    [1057, 1494],
    [450, 3315],
    [2163, 1895],
    [538, 532],
    [1399, 218],
    [146, 1552],
    [1755, 626],
    [822, 202],
    [1299, 663],
    [706, 1732],
    [2656, 401],
    [418, 745],
    [762, 1038],
    [583, 1748],
    [1746, 1285],
    [527, 1169],
    [1314, 830],
    [556, 2116],
    [1073, 2321],
    [297, 570],
    [981, 403],
    [468, 1103],
    [1740, 243],
    [725, 179],
    [1255, 474],
    [1374, 1362],
    [1922, 912],
    [285, 947],
    [930, 700],
    [593, 1372],
    [1909, 576],
    [588, 916],
    [1110, 1116],
    [224, 2719],
    [1633, 2220],
    [402, 520],
    [1061, 448],
    [402, 1352],
    [1499, 775],
    [664, 589],
    [1081, 727],
    [801, 2206],
    [2165, 1157],
    [566, 802],
    [911, 1116],
    [306, 1703],
    [1792, 836],
    [655, 999],
    [1061, 1038],
    [298, 2089],
    [1110, 1753],
    [361, 311],
    [970, 239],
    [265, 1231],
    [1495, 573],
    [566, 262],
    [1569, 293],
    [1341, 1144],
    [2271, 544],
    [214, 877],
    [847, 719],
    [794, 1384],
    [2067, 274],
    [703, 688],
    [1099, 1306],
    [391, 2947],
    [2024, 1670],
    [471, 525],
    [1245, 290],
    [264, 1557],
    [1568, 807],
    [718, 399],
    [1193, 685],
    [883, 1594],
    [2729, 764],
    [500, 754],
    [809, 1108],
    [541, 1648],
    [1523, 1385],
    [614, 1196],
    [1209, 847],
    [345, 2242],
    [1442, 1747],
    [199, 560],
    [1092, 194],
    [349, 1253],
    [1653, 507],
    [625, 354],
    [1376, 431],
    [1187, 1465],
    [2164, 872],
    [360, 974],
    [1008, 698],
    [704, 1346],
    [2114, 452],
    [720, 816],
    [1240, 1089],
    [439, 2475],
    [1498, 2040],
    [336, 718],
    [1213, 187],
    [451, 1450],
    [1368, 885],
    [592, 578],
    [1131, 531],
    [861, 1855],
    [1764, 1500],
    [444, 970],
    [935, 903],
    [424, 1687],
    [1633, 1102],
    [793, 897],
    [1060, 897],
    [185, 2011],
    [1205, 1855],
];

const QCELP_LSPVQ3: [[i16; 2]; 128] = [
    [225, 283],
    [1296, 355],
    [543, 343],
    [2073, 274],
    [204, 1099],
    [1562, 523],
    [1388, 161],
    [2784, 274],
    [112, 849],
    [1870, 175],
    [1189, 160],
    [1490, 1088],
    [969, 1115],
    [659, 3322],
    [1158, 1073],
    [3183, 1363],
    [517, 223],
    [1740, 223],
    [704, 387],
    [2637, 234],
    [692, 1005],
    [1287, 1610],
    [952, 532],
    [2393, 646],
    [490, 552],
    [1619, 657],
    [845, 670],
    [1784, 2280],
    [191, 1775],
    [272, 2868],
    [942, 952],
    [2628, 1479],
    [278, 579],
    [1565, 218],
    [814, 180],
    [2379, 187],
    [276, 1444],
    [1199, 1223],
    [1200, 349],
    [3009, 307],
    [312, 844],
    [1898, 306],
    [863, 470],
    [1685, 1241],
    [513, 1727],
    [711, 2233],
    [1085, 864],
    [3398, 527],
    [414, 440],
    [1356, 612],
    [964, 147],
    [2173, 738],
    [465, 1292],
    [877, 1749],
    [1104, 689],
    [2105, 1311],
    [580, 864],
    [1895, 752],
    [652, 609],
    [1485, 1699],
    [514, 1400],
    [386, 2131],
    [933, 798],
    [2473, 986],
    [334, 360],
    [1375, 398],
    [621, 276],
    [2183, 280],
    [311, 1114],
    [1382, 807],
    [1284, 175],
    [2605, 636],
    [230, 816],
    [1739, 408],
    [1074, 176],
    [1619, 1120],
    [784, 1371],
    [448, 3050],
    [1189, 880],
    [3039, 1165],
    [424, 241],
    [1672, 186],
    [815, 333],
    [2432, 324],
    [584, 1029],
    [1137, 1546],
    [1015, 585],
    [2198, 995],
    [574, 581],
    [1746, 647],
    [733, 740],
    [1938, 1737],
    [347, 1710],
    [373, 2429],
    [787, 1061],
    [2439, 1438],
    [185, 536],
    [1489, 178],
    [703, 216],
    [2178, 487],
    [154, 1421],
    [1414, 994],
    [1103, 352],
    [3072, 473],
    [408, 819],
    [2055, 168],
    [998, 354],
    [1917, 1140],
    [665, 1799],
    [993, 2213],
    [1234, 631],
    [3003, 762],
    [373, 620],
    [1518, 425],
    [913, 300],
    [1966, 836],
    [402, 1185],
    [948, 1385],
    [1121, 555],
    [1802, 1509],
    [474, 886],
    [1888, 610],
    [739, 585],
    [1231, 2379],
    [661, 1335],
    [205, 2211],
    [823, 822],
    [2480, 1179],
];

const QCELP_LSPVQ4: [[i16; 2]; 64] = [
    [348, 311],
    [812, 1145],
    [552, 461],
    [1826, 263],
    [601, 675],
    [1730, 172],
    [1523, 193],
    [2449, 277],
    [334, 668],
    [805, 1441],
    [1319, 207],
    [1684, 910],
    [582, 1318],
    [1403, 1098],
    [979, 832],
    [2700, 1359],
    [624, 228],
    [1292, 979],
    [800, 195],
    [2226, 285],
    [730, 862],
    [1537, 601],
    [1115, 509],
    [2720, 354],
    [218, 1167],
    [1212, 1538],
    [1074, 247],
    [1674, 1710],
    [322, 2142],
    [1263, 777],
    [981, 556],
    [2119, 1710],
    [193, 596],
    [1035, 957],
    [694, 397],
    [1997, 253],
    [743, 603],
    [1584, 321],
    [1346, 346],
    [2221, 708],
    [451, 732],
    [1040, 1415],
    [1184, 230],
    [1853, 919],
    [310, 1661],
    [1625, 706],
    [856, 843],
    [2902, 702],
    [467, 348],
    [1108, 1048],
    [859, 306],
    [1964, 463],
    [560, 1013],
    [1425, 533],
    [1142, 634],
    [2391, 879],
    [397, 1084],
    [1345, 1700],
    [976, 248],
    [1887, 1189],
    [644, 2087],
    [1262, 603],
    [877, 550],
    [2203, 1307],
];

const QCELP_LSPVQ5: [[i16; 2]; 64] = [
    [360, 222],
    [820, 1097],
    [601, 319],
    [1656, 198],
    [604, 513],
    [1552, 141],
    [1391, 155],
    [2474, 261],
    [269, 785],
    [1463, 646],
    [1123, 191],
    [2015, 223],
    [785, 844],
    [1202, 1011],
    [980, 807],
    [3014, 793],
    [570, 180],
    [1135, 1382],
    [778, 256],
    [1901, 179],
    [807, 622],
    [1461, 458],
    [1231, 178],
    [2028, 821],
    [387, 927],
    [1496, 1004],
    [888, 392],
    [2246, 341],
    [295, 1462],
    [1156, 694],
    [1022, 473],
    [2226, 1364],
    [210, 478],
    [1029, 1020],
    [722, 181],
    [1730, 251],
    [730, 488],
    [1465, 293],
    [1303, 326],
    [2595, 387],
    [458, 584],
    [1569, 742],
    [1029, 173],
    [1910, 495],
    [605, 1159],
    [1268, 719],
    [973, 646],
    [2872, 428],
    [443, 334],
    [835, 1465],
    [912, 138],
    [1716, 442],
    [620, 778],
    [1316, 450],
    [1186, 335],
    [1446, 1665],
    [486, 1050],
    [1675, 1019],
    [880, 278],
    [2214, 202],
    [539, 1564],
    [1142, 533],
    [984, 391],
    [2130, 1089],
];

const QCELP_LSPVQ: [&[[i16; 2]]; 5] = [
    &QCELP_LSPVQ1,
    &QCELP_LSPVQ2,
    &QCELP_LSPVQ3,
    &QCELP_LSPVQ4,
    &QCELP_LSPVQ5,
];

// QCELPFrame byte offsets: cbsign 0, cbgain 16, cindex 32, plag 48, pfrac 52, pgain 56,
// lspv 60, reserved 70.
const CB: usize = 0;
const CG: usize = 16;
const CI: usize = 32;
const PLAG: usize = 48;
const PFRAC: usize = 52;
const PGAIN: usize = 56;
const LSPV: usize = 60;
const RESERVED: usize = 70;

const FULL_BITMAP: &[(usize, u8, u8)] = &[
    (LSPV + 2, 0, 3),
    (LSPV + 1, 0, 7),
    (LSPV, 0, 6),
    (LSPV + 4, 0, 6),
    (LSPV + 3, 0, 6),
    (LSPV + 2, 3, 4),
    (CB, 0, 1),
    (CG, 0, 4),
    (PFRAC, 0, 1),
    (PLAG, 0, 7),
    (PGAIN, 0, 3),
    (CI + 1, 0, 4),
    (CB + 1, 0, 1),
    (CG + 1, 0, 4),
    (CI, 0, 7),
    (CG + 3, 0, 1),
    (CI + 2, 0, 7),
    (CB + 2, 0, 1),
    (CG + 2, 0, 4),
    (CI + 1, 4, 3),
    (PLAG + 1, 0, 3),
    (PGAIN + 1, 0, 3),
    (CI + 3, 0, 7),
    (CB + 3, 0, 1),
    (CG + 3, 1, 2),
    (CI + 4, 0, 6),
    (CB + 4, 0, 1),
    (CG + 4, 0, 4),
    (PFRAC + 1, 0, 1),
    (PLAG + 1, 3, 4),
    (CG + 6, 0, 3),
    (CI + 5, 0, 7),
    (CB + 5, 0, 1),
    (CG + 5, 0, 4),
    (CI + 4, 6, 1),
    (CI + 7, 0, 3),
    (CB + 7, 0, 1),
    (CG + 7, 0, 3),
    (CI + 6, 0, 7),
    (CB + 6, 0, 1),
    (CG + 6, 3, 1),
    (CG + 8, 0, 1),
    (PFRAC + 2, 0, 1),
    (PLAG + 2, 0, 7),
    (PGAIN + 2, 0, 3),
    (CI + 7, 3, 4),
    (CB + 9, 0, 1),
    (CG + 9, 0, 4),
    (CI + 8, 0, 7),
    (CB + 8, 0, 1),
    (CG + 8, 1, 3),
    (CI + 10, 0, 4),
    (CB + 10, 0, 1),
    (CG + 10, 0, 4),
    (CI + 9, 0, 7),
    (PGAIN + 3, 0, 2),
    (CI + 11, 0, 7),
    (CB + 11, 0, 1),
    (CG + 11, 0, 3),
    (CI + 10, 4, 3),
    (CI + 12, 0, 2),
    (CB + 12, 0, 1),
    (CG + 12, 0, 4),
    (PFRAC + 3, 0, 1),
    (PLAG + 3, 0, 7),
    (PGAIN + 3, 2, 1),
    (CI + 13, 0, 6),
    (CB + 13, 0, 1),
    (CG + 13, 0, 4),
    (CI + 12, 2, 5),
    (CG + 15, 0, 3),
    (CI + 14, 0, 7),
    (CB + 14, 0, 1),
    (CG + 14, 0, 4),
    (CI + 13, 6, 1),
    (RESERVED, 0, 2),
    (CI + 15, 0, 7),
    (CB + 15, 0, 1),
];

const HALF_BITMAP: &[(usize, u8, u8)] = &[
    (LSPV + 2, 0, 3),
    (LSPV + 1, 0, 7),
    (LSPV, 0, 6),
    (LSPV + 4, 0, 6),
    (LSPV + 3, 0, 6),
    (LSPV + 2, 3, 4),
    (CB, 0, 1),
    (CG, 0, 4),
    (PFRAC, 0, 1),
    (PLAG, 0, 7),
    (PGAIN, 0, 3),
    (PLAG + 1, 0, 6),
    (PGAIN + 1, 0, 3),
    (CI, 0, 7),
    (PGAIN + 2, 0, 2),
    (CI + 1, 0, 7),
    (CB + 1, 0, 1),
    (CG + 1, 0, 4),
    (PFRAC + 1, 0, 1),
    (PLAG + 1, 6, 1),
    (CI + 2, 0, 2),
    (CB + 2, 0, 1),
    (CG + 2, 0, 4),
    (PFRAC + 2, 0, 1),
    (PLAG + 2, 0, 7),
    (PGAIN + 2, 2, 1),
    (PFRAC + 3, 0, 1),
    (PLAG + 3, 0, 7),
    (PGAIN + 3, 0, 3),
    (CI + 2, 2, 5),
    (CI + 3, 0, 7),
    (CB + 3, 0, 1),
    (CG + 3, 0, 4),
];

const QUARTER_BITMAP: &[(usize, u8, u8)] = &[
    (LSPV + 2, 0, 3),
    (LSPV + 1, 0, 7),
    (LSPV, 0, 6),
    (LSPV + 4, 0, 6),
    (LSPV + 3, 0, 6),
    (LSPV + 2, 3, 4),
    (CG + 3, 0, 4),
    (CG + 2, 0, 4),
    (CG + 1, 0, 4),
    (CG, 0, 4),
    (RESERVED, 0, 2),
    (CG + 4, 0, 4),
];

const OCTAVE_BITMAP: &[(usize, u8, u8)] = &[
    (CB + 15, 3, 1),
    (LSPV, 0, 1),
    (LSPV + 1, 0, 1),
    (LSPV + 2, 0, 1),
    (CB + 15, 2, 1),
    (LSPV + 3, 0, 1),
    (LSPV + 4, 0, 1),
    (LSPV + 5, 0, 1),
    (CB + 15, 1, 1),
    (LSPV + 6, 0, 1),
    (LSPV + 7, 0, 1),
    (LSPV + 8, 0, 1),
    (CB + 15, 0, 1),
    (LSPV + 9, 0, 1),
    (CG, 0, 2),
    (RESERVED, 0, 4),
];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rate {
    Ifq = -1,
    Silence = 0,
    Octave = 1,
    Quarter = 2,
    Half = 3,
    Full = 4,
}

impl Rate {
    fn from_i64(v: i64) -> Rate {
        match v {
            -1 => Rate::Ifq,
            0 => Rate::Silence,
            1 => Rate::Octave,
            2 => Rate::Quarter,
            3 => Rate::Half,
            _ => Rate::Full,
        }
    }
}

struct BitReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> BitReader<'a> {
    fn get_bits(&mut self, n: u8) -> u8 {
        let mut v = 0u8;
        for _ in 0..n {
            let byte = self.pos / 8;
            let bit = 7 - (self.pos % 8);
            let b = if byte < self.buf.len() {
                (self.buf[byte] >> bit) & 1
            } else {
                0
            };
            v = (v << 1) | b;
            self.pos += 1;
        }
        v
    }
}

struct Qcelp {
    bitrate: Rate,
    frame: [u8; 71],
    erasure_count: u8,
    octave_count: u8,
    prev_lspf: [f32; 10],
    predictor_lspf: [f32; 10],
    pitch_synthesis_filter_mem: [f32; 303],
    pitch_pre_filter_mem: [f32; 303],
    rnd_fir_filter_mem: [f32; 180],
    formant_mem: [f32; 170],
    last_codebook_gain: f32,
    prev_g1: [i32; 2],
    prev_bitrate: Rate,
    pitch_gain: [f32; 4],
    pitch_lag: [u8; 4],
    first16bits: u16,
    warned_buf_mismatch_bitrate: bool,
    postfilter_synth_mem: [f32; 10],
    postfilter_agc_mem: f32,
    postfilter_tilt_mem: f32,
}

fn clip_i32(v: i32, lo: i32, hi: i32) -> i32 {
    v.max(lo).min(hi)
}

fn scalarproduct(a: &[f32]) -> f32 {
    let mut p = 0.0f32;
    for &v in a {
        p += v * v;
    }
    p
}

fn weighted_vector_sumf(out: &mut [f32; 10], in_a: &[f32; 10], in_b: &[f32; 10], wa: f32, wb: f32) {
    for i in 0..10 {
        out[i] = wa * in_a[i] + wb * in_b[i];
    }
}

fn lsp2polyf(lsp: &[f64; 10], f: &mut [f64; 6], half: usize) {
    f[0] = 1.0;
    f[1] = -2.0 * lsp[0];
    for i in 2..=half {
        let val = -2.0 * lsp[2 * i - 2];
        f[i] = val * f[i - 1] + 2.0 * f[i - 2];
        for j in (2..=i - 1).rev() {
            f[j] += f[j - 1] * val + f[j - 2];
        }
        f[1] += val;
    }
}

fn acelp_lspd2lpc(lsp: &[f64; 10], lpc: &mut [f32; 10]) {
    let mut pa = [0.0f64; 6];
    let mut qa = [0.0f64; 6];
    // lsp+1 subset for lsp2polyf: build an array whose even positions are original odd entries.
    lsp2polyf(lsp, &mut pa, 5);
    let mut shifted = [0.0f64; 10];
    shifted[..9].copy_from_slice(&lsp[1..10]);
    lsp2polyf(&shifted, &mut qa, 5);
    for h in (0..5).rev() {
        let paf = pa[h + 1] + pa[h];
        let qaf = qa[h + 1] - qa[h];
        lpc[h] = (0.5 * (paf + qaf)) as f32;
        lpc[2 * 5 - 1 - h] = (0.5 * (paf - qaf)) as f32;
    }
}

fn celp_lp_synthesis_filterf(out: &mut [f32], off: usize, coeffs: &[f32; 10], input: &[f32]) {
    let len = input.len();
    let mut n = 0usize;
    let fc = coeffs;
    let a = fc[0];
    let mut b = fc[1];
    let mut c = fc[2];
    b -= fc[0] * fc[0];
    c -= fc[1] * fc[0];
    c -= fc[0] * b;
    let mut old0 = out[off - 4];
    let mut old1 = out[off - 3];
    let mut old2 = out[off - 2];
    let mut old3 = out[off - 1];
    let mut o = off;
    while n + 4 <= len {
        let mut out0 = input[n];
        let mut out1 = input[n + 1];
        let mut out2 = input[n + 2];
        let mut out3 = input[n + 3];
        out0 -= fc[2] * old1;
        out1 -= fc[2] * old2;
        out2 -= fc[2] * old3;
        out0 -= fc[1] * old2;
        out1 -= fc[1] * old3;
        out0 -= fc[0] * old3;
        let mut val = fc[3];
        out0 -= val * old0;
        out1 -= val * old1;
        out2 -= val * old2;
        out3 -= val * old3;
        let mut i = 5;
        while i < 10 {
            old3 = out[o - i];
            val = fc[i - 1];
            out0 -= val * old3;
            out1 -= val * old0;
            out2 -= val * old1;
            out3 -= val * old2;
            old2 = out[o - i - 1];
            val = fc[i];
            out0 -= val * old2;
            out1 -= val * old3;
            out2 -= val * old0;
            out3 -= val * old1;
            std::mem::swap(&mut old0, &mut old2);
            old1 = old3;
            i += 2;
        }
        let tmp0 = out0;
        let tmp1 = out1;
        let tmp2 = out2;
        out3 -= a * tmp2;
        out2 -= a * tmp1;
        out1 -= a * tmp0;
        out3 -= b * tmp1;
        out2 -= b * tmp0;
        out3 -= c * tmp0;
        out[o] = out0;
        out[o + 1] = out1;
        out[o + 2] = out2;
        out[o + 3] = out3;
        old0 = out0;
        old1 = out1;
        old2 = out2;
        old3 = out3;
        o += 4;
        n += 4;
    }
    while n < len {
        let pos = off + n;
        out[pos] = input[n];
        for i in 1..=10 {
            out[pos] -= fc[i - 1] * out[pos - i];
        }
        n += 1;
    }
}

fn celp_lp_zero_synthesis_filterf(
    out: &mut [f32],
    coeffs: &[f32; 10],
    input_all: &[f32],
    in_off: usize,
    len: usize,
) {
    for n in 0..len {
        let mut v = input_all[in_off + n];
        for i in 1..=10 {
            v += coeffs[i - 1] * input_all[in_off + n - i];
        }
        out[n] = v;
    }
}

impl Qcelp {
    fn new() -> Qcelp {
        let mut prev_lspf = [0.0f32; 10];
        for i in 0..10 {
            prev_lspf[i] = ((i + 1) as f64 / 11.0) as f32;
        }
        Qcelp {
            bitrate: Rate::Silence,
            frame: [0u8; 71],
            erasure_count: 0,
            octave_count: 0,
            prev_lspf,
            predictor_lspf: [0.0f32; 10],
            pitch_synthesis_filter_mem: [0.0f32; 303],
            pitch_pre_filter_mem: [0.0f32; 303],
            rnd_fir_filter_mem: [0.0f32; 180],
            formant_mem: [0.0f32; 170],
            last_codebook_gain: 0.0,
            prev_g1: [0; 2],
            prev_bitrate: Rate::Silence,
            pitch_gain: [0.0f32; 4],
            pitch_lag: [0u8; 4],
            first16bits: 0,
            warned_buf_mismatch_bitrate: false,
            postfilter_synth_mem: [0.0f32; 10],
            postfilter_agc_mem: 0.0,
            postfilter_tilt_mem: 0.0,
        }
    }

    fn field(&self, off: usize) -> u8 {
        self.frame[off]
    }

    fn bitrate_from_size(buf_size: usize) -> Rate {
        match buf_size {
            35 => Rate::Full,
            17 => Rate::Half,
            8 => Rate::Quarter,
            4 => Rate::Octave,
            1 => Rate::Silence,
            _ => Rate::Ifq,
        }
    }

    fn determine_bitrate(&mut self, buf_size: usize, buf: &[u8]) -> (Rate, usize) {
        let mut off = 0usize;
        let mut bitrate = Self::bitrate_from_size(buf_size);
        if bitrate != Rate::Ifq {
            let claimed = buf[0] as i64;
            if (bitrate as i64) > claimed {
                if !self.warned_buf_mismatch_bitrate {
                    self.warned_buf_mismatch_bitrate = true;
                }
                bitrate = Rate::from_i64(claimed);
            } else if (bitrate as i64) < claimed {
                return (Rate::Ifq, off);
            }
            off = 1;
        } else {
            let guessed = Self::bitrate_from_size(buf_size + 1);
            if guessed != Rate::Ifq {
                bitrate = guessed;
            } else {
                return (Rate::Ifq, off);
            }
        }
        (bitrate, off)
    }

    fn decode_lspf(&mut self, lspf: &mut [f32; 10]) -> bool {
        let bitrate = self.bitrate;
        if bitrate == Rate::Octave || bitrate == Rate::Ifq {
            let predictors: [f32; 10] =
                if self.prev_bitrate != Rate::Octave && self.prev_bitrate != Rate::Ifq {
                    self.prev_lspf
                } else {
                    self.predictor_lspf
                };
            let smooth: f32;
            if bitrate == Rate::Octave {
                self.octave_count = self.octave_count.wrapping_add(1);
                let one_minus = 1.0f64 - QCELP_LSP_OCTAVE_PREDICTOR;
                for i in 0..10 {
                    let spread = if self.field(LSPV + i) != 0 {
                        QCELP_LSP_SPREAD_FACTOR
                    } else {
                        -QCELP_LSP_SPREAD_FACTOR
                    };
                    let v = (spread
                        + predictors[i] as f64 * QCELP_LSP_OCTAVE_PREDICTOR
                        + (i + 1) as f64 * (one_minus / 11.0)) as f32;
                    self.predictor_lspf[i] = v;
                    lspf[i] = v;
                }
                smooth = if self.octave_count < 10 {
                    0.875f64
                } else {
                    0.1f64
                } as f32;
            } else {
                let mut erasure_coeff: f32 = QCELP_LSP_OCTAVE_PREDICTOR as f32;
                if self.erasure_count > 1 {
                    let m = if self.erasure_count < 4 {
                        0.9f64
                    } else {
                        0.7f64
                    };
                    erasure_coeff = (erasure_coeff as f64 * m) as f32;
                }
                for i in 0..10 {
                    let v = ((i + 1) as f32 * (1.0f32 - erasure_coeff) / 11.0f32)
                        + erasure_coeff * predictors[i];
                    self.predictor_lspf[i] = v;
                    lspf[i] = v;
                }
                smooth = 0.125;
            }
            // Check stability of the LSP frequencies.
            if (lspf[0] as f64) < QCELP_LSP_SPREAD_FACTOR {
                lspf[0] = QCELP_LSP_SPREAD_FACTOR as f32;
            }
            for i in 1..10 {
                let cand = lspf[i - 1] as f64 + QCELP_LSP_SPREAD_FACTOR;
                if (lspf[i] as f64) <= cand {
                    lspf[i] = cand as f32;
                }
            }
            let top = 1.0 - QCELP_LSP_SPREAD_FACTOR;
            if (lspf[9] as f64) >= top {
                lspf[9] = top as f32;
            }
            for i in (1..10).rev() {
                let cand = lspf[i] as f64 - QCELP_LSP_SPREAD_FACTOR;
                if (lspf[i - 1] as f64) > cand {
                    lspf[i - 1] = cand as f32;
                }
            }
            let prev = self.prev_lspf;
            let curr = *lspf;
            let wb = (1.0f64 - smooth as f64) as f32;
            weighted_vector_sumf(lspf, &curr, &prev, smooth, wb);
        } else {
            self.octave_count = 0;
            let mut tmp_lspf = 0.0f32;
            for i in 0..5 {
                let code = self.field(LSPV + i) as usize;
                let pair = QCELP_LSPVQ[i][code];
                tmp_lspf = (tmp_lspf as f64 + pair[0] as f64 * 0.0001) as f32;
                lspf[2 * i] = tmp_lspf;
                tmp_lspf = (tmp_lspf as f64 + pair[1] as f64 * 0.0001) as f32;
                lspf[2 * i + 1] = tmp_lspf;
            }
            if bitrate == Rate::Quarter {
                if (lspf[9] as f64) <= 0.70 || (lspf[9] as f64) >= 0.97 {
                    return false;
                }
                for i in 3..10 {
                    if ((lspf[i] - lspf[i - 2]) as f64).abs() < 0.08 {
                        return false;
                    }
                }
            } else {
                if (lspf[9] as f64) <= 0.66 || (lspf[9] as f64) >= 0.985 {
                    return false;
                }
                for i in 4..10 {
                    if ((lspf[i] - lspf[i - 4]) as f64).abs() < 0.0931 {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn decode_gain_and_index(&mut self, gain: &mut [f32; 16]) {
        let bitrate = self.bitrate;
        if bitrate >= Rate::Quarter {
            let subframes_count = match bitrate {
                Rate::Full => 16,
                Rate::Half => 4,
                _ => 5,
            };
            let mut g1 = [0i32; 16];
            for i in 0..subframes_count {
                g1[i] = 4 * self.field(CG + i) as i32;
                if bitrate == Rate::Full && ((i + 1) & 3) == 0 {
                    g1[i] += clip_i32((g1[i - 1] + g1[i - 2] + g1[i - 3]) / 3 - 6, 0, 32);
                }
                gain[i] = QCELP_G12GA[g1[i] as usize];
                if self.field(CB + i) != 0 {
                    gain[i] = -gain[i];
                    self.frame[CI + i] = (self.frame[CI + i].wrapping_sub(89)) & 127;
                }
            }
            self.prev_g1[0] = g1[subframes_count - 2];
            self.prev_g1[1] = g1[subframes_count - 1];
            self.last_codebook_gain = QCELP_G12GA[g1[subframes_count - 1] as usize];
            if bitrate == Rate::Quarter {
                gain[7] = gain[4];
                gain[6] = (0.4 * gain[3] as f64 + 0.6 * gain[4] as f64) as f32;
                gain[5] = gain[3];
                gain[4] = (0.8 * gain[2] as f64 + 0.2 * gain[3] as f64) as f32;
                gain[3] = (0.2 * gain[1] as f64 + 0.8 * gain[2] as f64) as f32;
                gain[2] = gain[1];
                gain[1] = (0.6 * gain[0] as f64 + 0.4 * gain[1] as f64) as f32;
            }
        } else if bitrate != Rate::Silence {
            let subframes_count: usize;
            let mut g1_0: i32;
            if bitrate == Rate::Octave {
                g1_0 = 2 * self.field(CG) as i32
                    + clip_i32((self.prev_g1[0] + self.prev_g1[1]) / 2 - 5, 0, 54);
                subframes_count = 8;
            } else {
                g1_0 = self.prev_g1[1];
                match self.erasure_count {
                    1 => {}
                    2 => g1_0 -= 1,
                    3 => g1_0 -= 2,
                    _ => g1_0 -= 6,
                }
                if g1_0 < 0 {
                    g1_0 = 0;
                }
                subframes_count = 4;
            }
            let slope = (0.5 * (QCELP_G12GA[g1_0 as usize] as f64 - self.last_codebook_gain as f64)
                / subframes_count as f64) as f32;
            for i in 1..=subframes_count {
                gain[i - 1] = self.last_codebook_gain + slope * i as f32;
            }
            self.last_codebook_gain = gain[subframes_count - 1];
            self.prev_g1[0] = self.prev_g1[1];
            self.prev_g1[1] = g1_0;
        }
    }

    fn codebook_sanity_check(&self) -> bool {
        let mut prev_diff = 0i32;
        for i in 1..5 {
            let diff = self.field(CG + i) as i32 - self.field(CG + i - 1) as i32;
            if diff.abs() > 10 || (diff - prev_diff).abs() > 12 {
                return false;
            }
            prev_diff = diff;
        }
        true
    }

    fn compute_svector(&mut self, gain: &[f32; 16], cdn: &mut [f32; 160]) {
        let bitrate = self.bitrate;
        match bitrate {
            Rate::Full => {
                let mut p = 0usize;
                for i in 0..16 {
                    let tmp_gain = (gain[i] as f64 * 0.01) as f32;
                    let cindex = -(self.field(CI + i) as i32);
                    for j in 0..10 {
                        let idx = ((cindex + j) & 127) as usize;
                        cdn[p] = tmp_gain * QCELP_RATE_FULL_CODEBOOK[idx] as f32;
                        p += 1;
                    }
                }
            }
            Rate::Half => {
                let mut p = 0usize;
                for i in 0..4 {
                    let tmp_gain = (gain[i] as f64 * 0.5) as f32;
                    let cindex = -(self.field(CI + i) as i32);
                    for j in 0..40 {
                        let idx = ((cindex + j) & 127) as usize;
                        cdn[p] = tmp_gain * QCELP_RATE_HALF_CODEBOOK[idx] as f32;
                        p += 1;
                    }
                }
            }
            Rate::Quarter => {
                let cbseed = (((self.field(LSPV + 4) & 0x03) as u32) << 14
                    | ((self.field(LSPV + 3) & 0x3f) as u32) << 8
                    | ((self.field(LSPV + 2) & 0x60) as u32) << 1
                    | ((self.field(LSPV + 1) & 0x07) as u32) << 3
                    | ((self.field(LSPV) & 0x38) as u32) >> 3) as u16;
                let mut cbseed = cbseed;
                let mut p = 0usize;
                for i in 0..8 {
                    let tmp_gain = (gain[i] as f64 * (QCELP_SQRT1887 / 32768.0)) as f32;
                    for _k in 0..20 {
                        cbseed = cbseed.wrapping_mul(521).wrapping_add(259);
                        let base = 20 + i * 20 + _k;
                        self.rnd_fir_filter_mem[base] = cbseed as i16 as f32;
                        let mut fir = 0.0f32;
                        for j in 0..10 {
                            let sum = self.rnd_fir_filter_mem[base - j]
                                + self.rnd_fir_filter_mem[base - 20 + j];
                            fir = (fir as f64 + QCELP_RND_FIR_COEFS[j] * sum as f64) as f32;
                        }
                        fir = (fir as f64
                            + QCELP_RND_FIR_COEFS[10] * self.rnd_fir_filter_mem[base - 10] as f64)
                            as f32;
                        cdn[p] = tmp_gain * fir;
                        p += 1;
                    }
                }
                let tail = self.rnd_fir_filter_mem[160..180].to_vec();
                self.rnd_fir_filter_mem[..20].copy_from_slice(&tail);
            }
            Rate::Octave => {
                let mut cbseed = self.first16bits;
                let mut p = 0usize;
                for i in 0..8 {
                    let tmp_gain = (gain[i] as f64 * (QCELP_SQRT1887 / 32768.0)) as f32;
                    for _ in 0..20 {
                        cbseed = cbseed.wrapping_mul(521).wrapping_add(259);
                        cdn[p] = tmp_gain * (cbseed as i16 as f32);
                        p += 1;
                    }
                }
            }
            Rate::Ifq => {
                let mut cbseed: u16 = (-44i32) as u16;
                let mut p = 0usize;
                for i in 0..4 {
                    let tmp_gain = (gain[i] as f64 * 0.01) as f32;
                    for _ in 0..40 {
                        cdn[p] =
                            tmp_gain * QCELP_RATE_FULL_CODEBOOK[(cbseed & 127) as usize] as f32;
                        cbseed = cbseed.wrapping_add(1);
                        p += 1;
                    }
                }
            }
            Rate::Silence => {
                for v in cdn.iter_mut() {
                    *v = 0.0;
                }
            }
        }
    }

    fn apply_gain_ctrl(v_out: &mut [f32; 160], v_ref: &[f32; 160], v_in: &[f32; 160]) {
        for i in (0..160).step_by(40) {
            let res = scalarproduct(&v_ref[i..i + 40]);
            let scalefactor = scalarproduct(&v_in[i..i + 40]);
            let sf = if scalefactor != 0.0 {
                ((res / scalefactor) as f64).sqrt() as f32
            } else {
                scalefactor
            };
            for k in 0..40 {
                v_out[i + k] = v_in[i + k] * sf;
            }
        }
    }

    fn do_pitchfilter(
        memory: &mut [f32; 303],
        v_in: &[f32; 160],
        gain: &[f32; 4],
        lag: &[u8; 4],
        pfrac: &[u8; 4],
    ) {
        for i in 0..4 {
            let out_base = 143 + 40 * i;
            if gain[i] != 0.0 {
                let lag_start = out_base - lag[i] as usize;
                for k in 0..40 {
                    let v_lag_idx = lag_start + k;
                    let v_out_idx = out_base + k;
                    let read = if pfrac[i] != 0 {
                        let mut acc = 0.0f32;
                        for j in 0..4 {
                            acc += QCELP_HAMMSINC_TABLE[j]
                                * (memory[v_lag_idx + j - 4] + memory[v_lag_idx + 3 - j]);
                        }
                        acc
                    } else {
                        memory[v_lag_idx]
                    };
                    memory[v_out_idx] = v_in[40 * i + k] + gain[i] * read;
                }
            } else {
                for k in 0..40 {
                    memory[out_base + k] = v_in[40 * i + k];
                }
            }
        }
        memory.copy_within(160..303, 0);
    }

    fn apply_pitch_filters(&mut self, cdn: &mut [f32; 160]) {
        let bitrate = self.bitrate;
        if bitrate >= Rate::Half
            || bitrate == Rate::Silence
            || (bitrate == Rate::Ifq && self.prev_bitrate >= Rate::Half)
        {
            if bitrate >= Rate::Half {
                for i in 0..4 {
                    self.pitch_gain[i] = if self.field(PLAG + i) != 0 {
                        ((self.field(PGAIN + i) as i32 + 1) as f64 * 0.25) as f32
                    } else {
                        0.0
                    };
                    self.pitch_lag[i] = self.field(PLAG + i) + 16;
                }
            } else {
                let max_pitch_gain: f64 = if bitrate == Rate::Ifq {
                    if self.erasure_count < 3 {
                        0.9 - 0.3 * (self.erasure_count as f64 - 1.0)
                    } else {
                        0.0
                    }
                } else {
                    1.0
                };
                for i in 0..4 {
                    if self.pitch_gain[i] as f64 > max_pitch_gain {
                        self.pitch_gain[i] = max_pitch_gain as f32;
                    }
                }
                self.frame[PFRAC..PFRAC + 4].fill(0);
            }
            let mut pfrac = [0u8; 4];
            pfrac.copy_from_slice(&self.frame[PFRAC..PFRAC + 4]);
            let cdn_in: [f32; 160] = *cdn;
            Self::do_pitchfilter(
                &mut self.pitch_synthesis_filter_mem,
                &cdn_in,
                &self.pitch_gain,
                &self.pitch_lag,
                &pfrac,
            );
            let synth: [f32; 160] = self.pitch_synthesis_filter_mem[143..303]
                .try_into()
                .unwrap();
            for i in 0..4 {
                let m = if self.pitch_gain[i] as f64 > 1.0 {
                    1.0
                } else {
                    self.pitch_gain[i] as f64
                };
                self.pitch_gain[i] = (0.5 * m) as f32;
            }
            Self::do_pitchfilter(
                &mut self.pitch_pre_filter_mem,
                &synth,
                &self.pitch_gain,
                &self.pitch_lag,
                &pfrac,
            );
            let pre: [f32; 160] = self.pitch_pre_filter_mem[143..303].try_into().unwrap();
            Self::apply_gain_ctrl(cdn, &synth, &pre);
        } else {
            let src: [f32; 143] = cdn[17..160].try_into().unwrap();
            self.pitch_synthesis_filter_mem[..143].copy_from_slice(&src);
            self.pitch_pre_filter_mem[..143].copy_from_slice(&src);
            self.pitch_gain = [0.0; 4];
            self.pitch_lag = [0; 4];
        }
    }

    fn lspf2lpc(lspf: &[f32; 10], lpc: &mut [f32; 10]) {
        let mut lsp = [0.0f64; 10];
        for i in 0..10 {
            lsp[i] = (std::f64::consts::PI * lspf[i] as f64).cos();
        }
        acelp_lspd2lpc(&lsp, lpc);
        let mut bandwidth_expansion_coeff = QCELP_BANDWIDTH_EXPANSION_COEFF;
        for i in 0..10 {
            lpc[i] = (lpc[i] as f64 * bandwidth_expansion_coeff) as f32;
            bandwidth_expansion_coeff *= QCELP_BANDWIDTH_EXPANSION_COEFF;
        }
    }

    fn interpolate_lpc(&self, curr_lspf: &[f32; 10], lpc: &mut [f32; 10], subframe_num: usize) {
        let weight: f32 = if self.bitrate >= Rate::Quarter {
            (0.25 * (subframe_num + 1) as f64) as f32
        } else if self.bitrate == Rate::Octave && subframe_num == 0 {
            0.625
        } else {
            1.0
        };
        if weight != 1.0 {
            let mut interpolated = [0.0f32; 10];
            let wb = (1.0f64 - weight as f64) as f32;
            weighted_vector_sumf(&mut interpolated, curr_lspf, &self.prev_lspf, weight, wb);
            Self::lspf2lpc(&interpolated, lpc);
        } else if self.bitrate >= Rate::Quarter || (self.bitrate == Rate::Ifq && subframe_num == 0)
        {
            Self::lspf2lpc(curr_lspf, lpc);
        } else if self.bitrate == Rate::Silence && subframe_num == 0 {
            Self::lspf2lpc(&self.prev_lspf, lpc);
        }
    }

    fn postfilter(&mut self, samples: &mut [f32; 160], lpc: &[f32; 10]) {
        const POW_0_775: [f32; 10] = [
            0.775000, 0.600625, 0.465484, 0.360750, 0.279582, 0.216676, 0.167924, 0.130141,
            0.100859, 0.078166,
        ];
        const POW_0_625: [f32; 10] = [
            0.625000, 0.390625, 0.244141, 0.152588, 0.095367, 0.059605, 0.037253, 0.023283,
            0.014552, 0.009095,
        ];
        let mut lpc_s = [0.0f32; 10];
        let mut lpc_p = [0.0f32; 10];
        for n in 0..10 {
            lpc_s[n] = lpc[n] * POW_0_625[n];
            lpc_p[n] = lpc[n] * POW_0_775[n];
        }
        let mut zero_out = [0.0f32; 160];
        celp_lp_zero_synthesis_filterf(&mut zero_out, &lpc_s, &self.formant_mem, 10, 160);
        let mut pole_out = [0.0f32; 170];
        pole_out[..10].copy_from_slice(&self.postfilter_synth_mem);
        celp_lp_synthesis_filterf(&mut pole_out, 10, &lpc_p, &zero_out);
        self.postfilter_synth_mem
            .copy_from_slice(&pole_out[160..170]);
        // ff_tilt_compensation(&postfilter_tilt_mem, 0.3, pole_out + 10, 160)
        let tilt = 0.3f32;
        let new_tilt_mem = pole_out[169];
        for i in (1..160).rev() {
            pole_out[10 + i] -= tilt * pole_out[10 + i - 1];
        }
        pole_out[10] -= tilt * self.postfilter_tilt_mem;
        self.postfilter_tilt_mem = new_tilt_mem;
        // ff_adaptive_gain_control(samples, pole_out + 10, speech_energ, 160, 0.9375, ...)
        let speech_energ = scalarproduct(&self.formant_mem[10..170]);
        let postfilter_energ = scalarproduct(&pole_out[10..170]);
        let mut gain_scale_factor = 1.0f32;
        if postfilter_energ != 0.0 {
            gain_scale_factor = ((speech_energ / postfilter_energ) as f64).sqrt() as f32;
        }
        gain_scale_factor = (gain_scale_factor as f64 * (1.0 - 0.9375f64)) as f32;
        let alpha = 0.9375f32;
        let mut mem = self.postfilter_agc_mem;
        for i in 0..160 {
            mem = alpha * mem + gain_scale_factor;
            samples[i] = pole_out[10 + i] * mem;
        }
        self.postfilter_agc_mem = mem;
    }

    fn decode_frame(&mut self, buf: &[u8]) -> [f32; 160] {
        let buf_size = buf.len();
        let mut out = [0.0f32; 160];
        let (rate, off) = self.determine_bitrate(buf_size, buf);
        self.bitrate = rate;
        let mut quantized_lspf = [0.0f32; 10];
        let mut lpc = [0.0f32; 10];
        let mut gain = [0.0f32; 16];
        let mut erased = rate == Rate::Ifq;
        if !erased && self.bitrate == Rate::Octave {
            let data = &buf[off..];
            self.first16bits = u16::from_be_bytes([data[0], data[1]]);
            if self.first16bits == 0xFFFF {
                erased = true;
            }
        }
        if !erased && self.bitrate > Rate::Silence {
            let data = &buf[off..];
            let bitmaps: &[(usize, u8, u8)] = match self.bitrate {
                Rate::Octave => OCTAVE_BITMAP,
                Rate::Quarter => QUARTER_BITMAP,
                Rate::Half => HALF_BITMAP,
                Rate::Full => FULL_BITMAP,
                _ => &[],
            };
            let mut br = BitReader { buf: data, pos: 0 };
            self.frame = [0u8; 71];
            for &(field, bitpos, bitlen) in bitmaps {
                let v = br.get_bits(bitlen);
                self.frame[field] |= v << bitpos;
            }
            if self.frame[RESERVED] != 0 {
                erased = true;
            }
            if !erased && self.bitrate == Rate::Quarter && !self.codebook_sanity_check() {
                erased = true;
            }
            if !erased && self.bitrate >= Rate::Half {
                for i in 0..4 {
                    if self.frame[PFRAC + i] != 0 && self.frame[PLAG + i] >= 124 {
                        erased = true;
                        break;
                    }
                }
            }
        }
        if !erased {
            self.decode_gain_and_index(&mut gain);
            self.compute_svector(&gain, &mut out);
            if !self.decode_lspf(&mut quantized_lspf) {
                erased = true;
            } else {
                self.apply_pitch_filters(&mut out);
            }
        }
        if erased {
            self.bitrate = Rate::Ifq;
            self.erasure_count = self.erasure_count.wrapping_add(1);
            self.decode_gain_and_index(&mut gain);
            self.compute_svector(&gain, &mut out);
            let _ = self.decode_lspf(&mut quantized_lspf);
            self.apply_pitch_filters(&mut out);
        } else {
            self.erasure_count = 0;
        }
        for i in 0..4 {
            self.interpolate_lpc(&quantized_lspf, &mut lpc, i);
            let off_out = 10 + 40 * i;
            let chunk: [f32; 40] = out[40 * i..40 * i + 40].try_into().unwrap();
            celp_lp_synthesis_filterf(&mut self.formant_mem, off_out, &lpc, &chunk);
        }
        self.postfilter(&mut out, &lpc);
        let tail: [f32; 10] = self.formant_mem[160..170].try_into().unwrap();
        self.formant_mem[..10].copy_from_slice(&tail);
        self.prev_lspf = quantized_lspf;
        self.prev_bitrate = self.bitrate;
        out
    }
}

/// Decode AIFF-C `Qclp` packets (block_align 35 full rate or 17 half rate from the `wave`
/// chunk; ffmpeg forces mono and 160 samples per packet, including a trailing short packet).
pub(crate) fn decode_qcelp(
    audio: &[u8],
    block_align: usize,
) -> Result<Vec<f32>, crate::AudioError> {
    let mut ctx = Qcelp::new();
    let mut out = Vec::new();
    if audio.is_empty() {
        return Ok(out);
    }
    let mut at = 0;
    while at < audio.len() {
        let end = (at + block_align).min(audio.len());
        let frame = ctx.decode_frame(&audio[at..end]);
        crate::ensure_source_room(out.len(), frame.len(), 1)?;
        out.extend_from_slice(&frame);
        at = end;
    }
    Ok(out)
}
