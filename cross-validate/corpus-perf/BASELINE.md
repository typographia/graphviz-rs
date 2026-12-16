# corpus-perf BASELINE (T9) — history, newest section last

Gate column: **ratio_perf** (`--profile perf` build vs the C reference); `ratio_rel` is the wasm size profile (`--release`, opt-level="z") shown for the Phase C profile lever.


---

## Run 2026-09-30T10:15:43Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-31-generic |
| taskset cores | 2,3 |
| date | 2026-09-30T10:15:43Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. `perf record/stat` unavailable unprivileged (kernel.perf_event_paranoid=4) — Phase C concern. |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|1602.994|3564.105|1216.615|1.32|2.93 |
| perf-clusters-m|376.865|797.653|282.117|1.34|2.83 |
| perf-crossings-l|916.352|1416.997|913.936|1.00|1.55 |
| perf-crossings-m|572.157|908.492|570.795|1.00|1.59 |
| perf-htmltables-m|463.568|683.425|310.847|1.49|2.20 |
| perf-layered-l|1127.004|1986.291|873.127|1.29|2.27 |
| perf-layered-m|804.257|1568.123|661.376|1.22|2.37 |
| perf-layered-s|392.327|781.240|314.672|1.25|2.48 |
| perf-mixed-m|605.821|939.537|614.679|0.99|1.53 |
| perf-wideflat-m|3773.861|5921.891|313.368|12.04|18.90 |
| **TOTAL** | **10635.206** | **18567.754** | **6071.532** | **1.75** | **3.06** |

---

## Run 2026-09-30T10:20:36Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-31-generic |
| taskset cores | 2,3 |
| date | 2026-09-30T10:20:36Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. `perf record/stat` unavailable unprivileged (kernel.perf_event_paranoid=4) — Phase C concern. |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|1645.952|3528.673|1137.618|1.45|3.10 |
| perf-clusters-m|373.931|795.947|278.036|1.34|2.86 |
| perf-crossings-l|930.235|1431.290|920.758|1.01|1.55 |
| perf-crossings-m|588.243|931.541|589.384|1.00|1.58 |
| perf-htmltables-m|482.422|732.172|317.482|1.52|2.31 |
| perf-layered-l|1150.874|2052.136|916.000|1.26|2.24 |
| perf-layered-m|827.276|1613.215|655.223|1.26|2.46 |
| perf-layered-s|410.514|778.631|323.485|1.27|2.41 |
| perf-mixed-m|582.402|904.948|578.120|1.01|1.57 |
| perf-wideflat-m|3720.587|5870.566|303.554|12.26|19.34 |
| **TOTAL** | **10712.436** | **18639.119** | **6019.660** | **1.78** | **3.10** |

---

## Run 2026-09-30T10:49:32Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-31-generic |
| taskset cores | 2,3 |
| date | 2026-09-30T10:49:32Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|1579.510|3496.145|1179.191|1.34|2.96 |
| perf-clusters-m|363.554|796.994|282.523|1.29|2.82 |
| perf-crossings-l|891.537|1454.587|912.554|0.98|1.59 |
| perf-crossings-m|575.756|948.689|574.024|1.00|1.65 |
| perf-htmltables-m|453.212|694.901|312.027|1.45|2.23 |
| perf-layered-l|1071.398|1950.450|837.486|1.28|2.33 |
| perf-layered-m|774.215|1525.332|616.653|1.26|2.47 |
| perf-layered-s|385.047|757.788|297.945|1.29|2.54 |
| perf-mixed-m|580.051|882.012|587.194|0.99|1.50 |
| perf-wideflat-m|3657.331|5790.034|305.653|11.97|18.94 |
| **TOTAL** | **10331.611** | **18296.932** | **5905.250** | **1.75** | **3.10** |

---

## Run 2026-09-30T22:00:24Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-31-generic |
| taskset cores | 2,3 |
| date | 2026-09-30T22:00:24Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|1298.512|2956.069|1207.270|1.08|2.45 |
| perf-clusters-m|303.873|689.897|273.162|1.11|2.53 |
| perf-crossings-l|865.755|1392.784|909.790|0.95|1.53 |
| perf-crossings-m|544.737|900.041|569.538|0.96|1.58 |
| perf-htmltables-m|382.455|540.259|345.012|1.11|1.57 |
| perf-layered-l|833.453|1577.679|858.228|0.97|1.84 |
| perf-layered-m|630.768|1335.645|670.573|0.94|1.99 |
| perf-layered-s|350.599|747.370|356.668|0.98|2.10 |
| perf-mixed-m|563.523|858.642|589.783|0.96|1.46 |
| perf-wideflat-m|920.220|2360.335|303.044|3.04|7.79 |
| **TOTAL** | **6693.895** | **13358.721** | **6083.068** | **1.10** | **2.20** |

---

## Run 2026-09-30T23:15:15Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-31-generic |
| taskset cores | 2,3 |
| date | 2026-09-30T23:15:15Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|1250.685|2847.044|1126.161|1.11|2.53 |
| perf-clusters-m|288.581|639.072|264.964|1.09|2.41 |
| perf-crossings-l|804.675|1368.047|897.821|0.90|1.52 |
| perf-crossings-m|512.383|880.810|567.093|0.90|1.55 |
| perf-htmltables-m|338.002|506.028|310.243|1.09|1.63 |
| perf-layered-l|779.095|1433.336|840.245|0.93|1.71 |
| perf-layered-m|602.307|1203.614|601.439|1.00|2.00 |
| perf-layered-s|302.158|626.951|298.465|1.01|2.10 |
| perf-mixed-m|509.251|769.555|577.354|0.88|1.33 |
| perf-wideflat-m|555.072|765.154|302.712|1.83|2.53 |
| **TOTAL** | **5942.209** | **11039.611** | **5786.497** | **1.03** | **1.91** |

---

## Run 2026-10-01T00:57:25Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-31-generic |
| taskset cores | 2,3 |
| date | 2026-10-01T00:57:25Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|980.098|1940.530|1147.662|0.85|1.69 |
| perf-clusters-m|222.843|463.265|281.466|0.79|1.65 |
| perf-crossings-l|842.493|1344.409|909.700|0.93|1.48 |
| perf-crossings-m|537.419|860.569|573.889|0.94|1.50 |
| perf-htmltables-m|246.413|362.882|312.682|0.79|1.16 |
| perf-layered-l|548.336|966.502|842.000|0.65|1.15 |
| perf-layered-m|458.526|838.353|611.690|0.75|1.37 |
| perf-layered-s|231.837|438.532|298.062|0.78|1.47 |
| perf-mixed-m|330.341|489.291|581.849|0.57|0.84 |
| perf-wideflat-m|302.117|410.924|300.155|1.01|1.37 |
| **TOTAL** | **4700.423** | **8115.257** | **5859.155** | **0.80** | **1.39** |

---

## Run 2026-10-01T00:59:41Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-31-generic |
| taskset cores | 2,3 |
| date | 2026-10-01T00:59:41Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|971.928|1920.057|1117.322|0.87|1.72 |
| perf-clusters-m|236.741|445.610|270.393|0.88|1.65 |
| perf-crossings-l|838.399|1334.268|913.098|0.92|1.46 |
| perf-crossings-m|535.223|866.798|566.561|0.94|1.53 |
| perf-htmltables-m|246.980|363.255|318.485|0.78|1.14 |
| perf-layered-l|558.313|991.711|918.152|0.61|1.08 |
| perf-layered-m|444.877|833.470|620.874|0.72|1.34 |
| perf-layered-s|227.325|433.011|305.345|0.74|1.42 |
| perf-mixed-m|326.956|484.321|590.987|0.55|0.82 |
| perf-wideflat-m|300.642|410.724|299.198|1.00|1.37 |
| **TOTAL** | **4687.384** | **8083.225** | **5920.415** | **0.79** | **1.37** |

---

## Run 2026-10-01T16:54:49Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| date | 2026-10-01T16:54:49Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|934.461|1924.586|1162.221|0.80|1.66 |
| perf-clusters-m|218.863|427.908|264.625|0.83|1.62 |
| perf-crossings-l|831.482|1361.778|901.892|0.92|1.51 |
| perf-crossings-m|527.879|887.362|576.895|0.92|1.54 |
| perf-htmltables-m|234.060|355.221|312.630|0.75|1.14 |
| perf-layered-l|532.370|963.664|846.992|0.63|1.14 |
| perf-layered-m|439.832|827.301|610.179|0.72|1.36 |
| perf-layered-s|220.428|430.724|295.081|0.75|1.46 |
| perf-mixed-m|320.780|475.185|557.949|0.57|0.85 |
| perf-wideflat-m|235.650|368.177|296.484|0.79|1.24 |
| **TOTAL** | **4495.805** | **8021.906** | **5824.948** | **0.77** | **1.38** |

---

## Run 2026-10-01T16:57:09Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| date | 2026-10-01T16:57:09Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|920.352|1896.465|1136.716|0.81|1.67 |
| perf-clusters-m|220.891|436.404|268.343|0.82|1.63 |
| perf-crossings-l|827.080|1357.364|904.237|0.91|1.50 |
| perf-crossings-m|523.349|863.829|559.171|0.94|1.54 |
| perf-htmltables-m|236.058|347.589|309.557|0.76|1.12 |
| perf-layered-l|526.438|960.379|830.841|0.63|1.16 |
| perf-layered-m|438.582|841.279|587.281|0.75|1.43 |
| perf-layered-s|221.847|433.439|293.135|0.76|1.48 |
| perf-mixed-m|319.637|475.215|576.025|0.55|0.82 |
| perf-wideflat-m|235.519|369.439|301.096|0.78|1.23 |
| **TOTAL** | **4469.753** | **7981.402** | **5766.402** | **0.78** | **1.38** |

---

## Run 2026-10-02T03:49:23Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| date | 2026-10-02T03:49:23Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|921.141|1858.792|1083.484|0.85|1.72 |
| perf-clusters-m|229.804|431.841|269.996|0.85|1.60 |
| perf-crossings-l|823.902|1332.171|904.127|0.91|1.47 |
| perf-crossings-m|523.279|868.824|565.516|0.93|1.54 |
| perf-htmltables-m|236.708|335.561|306.105|0.77|1.10 |
| perf-layered-l|536.504|942.390|824.352|0.65|1.14 |
| perf-layered-m|442.370|832.829|592.550|0.75|1.41 |
| perf-layered-s|223.710|430.760|295.190|0.76|1.46 |
| perf-mixed-m|323.172|468.626|556.609|0.58|0.84 |
| perf-wideflat-m|234.266|355.056|301.824|0.78|1.18 |
| **TOTAL** | **4494.856** | **7856.850** | **5699.753** | **0.79** | **1.38** |

---

## Run 2026-10-02T03:51:37Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| date | 2026-10-02T03:51:37Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|925.250|1842.377|1075.938|0.86|1.71 |
| perf-clusters-m|226.537|433.703|270.201|0.84|1.61 |
| perf-crossings-l|820.711|1315.676|890.376|0.92|1.48 |
| perf-crossings-m|523.168|852.300|563.890|0.93|1.51 |
| perf-htmltables-m|237.206|340.850|307.200|0.77|1.11 |
| perf-layered-l|529.575|953.210|813.862|0.65|1.17 |
| perf-layered-m|432.112|832.290|625.106|0.69|1.33 |
| perf-layered-s|220.383|430.434|296.993|0.74|1.45 |
| perf-mixed-m|323.567|469.639|557.075|0.58|0.84 |
| perf-wideflat-m|234.970|351.930|300.864|0.78|1.17 |
| **TOTAL** | **4473.479** | **7822.409** | **5701.505** | **0.78** | **1.37** |

---

## Run 2026-10-02T18:48:20Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| date | 2026-10-02T18:48:20Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=4 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|903.037|1819.524|1044.198|0.86|1.74 |
| perf-clusters-m|215.936|421.884|258.025|0.84|1.64 |
| perf-crossings-l|636.138|623.683|887.584|0.72|0.70 |
| perf-crossings-m|405.643|409.401|561.925|0.72|0.73 |
| perf-htmltables-m|227.656|336.363|305.193|0.75|1.10 |
| perf-layered-l|522.661|929.669|788.043|0.66|1.18 |
| perf-layered-m|429.541|811.872|578.074|0.74|1.40 |
| perf-layered-s|216.473|423.669|288.955|0.75|1.47 |
| perf-mixed-m|317.323|457.828|553.501|0.57|0.83 |
| perf-wideflat-m|224.171|350.224|293.080|0.76|1.19 |
| **TOTAL** | **4098.579** | **6584.117** | **5558.578** | **0.74** | **1.18** |

---

## Run 2026-10-02T18:50:37Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| date | 2026-10-02T18:50:37Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=4 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|897.621|1808.308|1031.099|0.87|1.75 |
| perf-clusters-m|218.429|419.830|256.945|0.85|1.63 |
| perf-crossings-l|635.215|622.070|888.665|0.71|0.70 |
| perf-crossings-m|404.085|407.233|559.830|0.72|0.73 |
| perf-htmltables-m|226.550|334.756|300.212|0.75|1.12 |
| perf-layered-l|521.371|926.630|790.209|0.66|1.17 |
| perf-layered-m|431.141|806.516|577.364|0.75|1.40 |
| perf-layered-s|214.216|421.571|289.585|0.74|1.46 |
| perf-mixed-m|310.590|460.850|547.848|0.57|0.84 |
| perf-wideflat-m|223.982|344.198|291.082|0.77|1.18 |
| **TOTAL** | **4083.200** | **6551.962** | **5532.839** | **0.74** | **1.18** |

---

## Run 2026-10-02T23:44:42Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| date | 2026-10-02T23:44:42Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=4 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|924.561|1870.570|1132.374|0.82|1.65 |
| perf-clusters-m|216.138|425.185|264.955|0.82|1.60 |
| perf-crossings-l|613.500|631.749|898.050|0.68|0.70 |
| perf-crossings-m|398.448|415.535|565.285|0.70|0.74 |
| perf-htmltables-m|235.408|345.108|313.390|0.75|1.10 |
| perf-layered-l|538.097|971.131|862.555|0.62|1.13 |
| perf-layered-m|446.785|857.270|604.536|0.74|1.42 |
| perf-layered-s|219.842|427.272|294.920|0.75|1.45 |
| perf-mixed-m|322.006|473.615|566.822|0.57|0.84 |
| perf-wideflat-m|235.110|362.388|303.675|0.77|1.19 |
| **TOTAL** | **4149.895** | **6779.823** | **5806.562** | **0.71** | **1.17** |

---

## Run 2026-10-02T23:46:50Z

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| date | 2026-10-02T23:46:50Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=4 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|980.225|2001.109|1214.041|0.81|1.65 |
| perf-clusters-m|224.097|431.985|272.480|0.82|1.59 |
| perf-crossings-l|623.980|643.060|902.462|0.69|0.71 |
| perf-crossings-m|392.733|416.929|571.765|0.69|0.73 |
| perf-htmltables-m|242.778|351.839|312.177|0.78|1.13 |
| perf-layered-l|539.822|973.543|920.828|0.59|1.06 |
| perf-layered-m|438.475|844.007|605.515|0.72|1.39 |
| perf-layered-s|218.371|430.056|293.065|0.75|1.47 |
| perf-mixed-m|323.716|483.592|575.125|0.56|0.84 |
| perf-wideflat-m|241.198|380.542|317.063|0.76|1.20 |
| **TOTAL** | **4225.395** | **6956.662** | **5984.521** | **0.71** | **1.16** |

---

## Run 2026-10-03T19:36:28Z (engine=dot)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| engine | dot |
| date | 2026-10-03T19:36:28Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=4 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|909.617|1866.959|1061.234|0.86|1.76 |
| perf-clusters-m|216.275|427.287|261.491|0.83|1.63 |
| perf-crossings-l|620.434|624.269|890.774|0.70|0.70 |
| perf-crossings-m|400.585|403.497|561.779|0.71|0.72 |
| perf-htmltables-m|230.003|340.153|302.828|0.76|1.12 |
| perf-layered-l|521.200|946.973|802.198|0.65|1.18 |
| perf-layered-m|430.536|816.584|584.481|0.74|1.40 |
| perf-layered-s|214.751|420.761|293.855|0.73|1.43 |
| perf-mixed-m|314.280|469.084|555.876|0.57|0.84 |
| perf-wideflat-m|228.673|355.085|295.609|0.77|1.20 |
| **TOTAL** | **4086.354** | **6670.652** | **5610.125** | **0.73** | **1.19** |

---

## Run 2026-10-04T05:29:55Z (engine=patchwork)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| engine | patchwork |
| date | 2026-10-04T05:29:55Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|21.571|28.563|21.815|0.99|1.31 |
| perf-clusters-m|12.718|15.330|12.032|1.06|1.27 |
| perf-crossings-l|12.678|14.903|11.065|1.15|1.35 |
| perf-crossings-m|9.433|11.302|8.209|1.15|1.38 |
| perf-htmltables-m|63.516|89.843|66.214|0.96|1.36 |
| perf-layered-l|30.169|38.256|29.464|1.02|1.30 |
| perf-layered-m|23.550|31.877|22.942|1.03|1.39 |
| perf-layered-s|16.451|21.263|17.092|0.96|1.24 |
| perf-mixed-m|23.249|32.399|23.950|0.97|1.35 |
| perf-wideflat-m|74.198|98.888|68.038|1.09|1.45 |
| **TOTAL** | **287.533** | **382.624** | **280.821** | **1.02** | **1.36** |

---

## Run 2026-10-04T23:50:50Z (engine=osage)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| engine | osage |
| date | 2026-10-04T23:50:50Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|73.443|114.833|70.855|1.04|1.62 |
| perf-clusters-m|36.725|52.693|39.913|0.92|1.32 |
| perf-crossings-l|45.553|67.261|57.623|0.79|1.17 |
| perf-crossings-m|35.572|52.085|45.573|0.78|1.14 |
| perf-htmltables-m|184.948|266.170|159.032|1.16|1.67 |
| perf-layered-l|98.711|148.165|117.075|0.84|1.27 |
| perf-layered-m|81.273|118.530|93.824|0.87|1.26 |
| perf-layered-s|52.803|75.915|63.539|0.83|1.19 |
| perf-mixed-m|128.380|203.034|135.376|0.95|1.50 |
| perf-wideflat-m|253.682|386.006|306.095|0.83|1.26 |
| **TOTAL** | **991.090** | **1484.692** | **1088.905** | **0.91** | **1.36** |

---

## Run 2026-10-05T16:15:31Z (engine=twopi)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| engine | twopi |
| date | 2026-10-05T16:15:31Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|45.983|60.564|71.968|0.64|0.84 |
| perf-clusters-m|19.589|25.721|27.653|0.71|0.93 |
| perf-crossings-l|24.574|34.891|27.344|0.90|1.28 |
| perf-crossings-m|20.348|26.110|23.547|0.86|1.11 |
| perf-htmltables-m|113.933|157.351|118.860|0.96|1.32 |
| perf-layered-l|160.696|206.745|543.936|0.30|0.38 |
| perf-layered-m|103.338|137.823|325.268|0.32|0.42 |
| perf-layered-s|56.275|73.498|135.584|0.42|0.54 |
| perf-mixed-m|88.989|167.005|79.896|1.11|2.09 |
| perf-wideflat-m|541.149|652.350|277.450|1.95|2.35 |
| **TOTAL** | **1174.874** | **1542.058** | **1631.506** | **0.72** | **0.95** |

---

## Run 2026-10-05T16:54:33Z (engine=twopi)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| engine | twopi |
| date | 2026-10-05T16:54:33Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|42.597|60.269|70.782|0.60|0.85 |
| perf-clusters-m|18.466|25.447|27.479|0.67|0.93 |
| perf-crossings-l|23.867|32.613|26.324|0.91|1.24 |
| perf-crossings-m|19.133|26.367|22.576|0.85|1.17 |
| perf-htmltables-m|113.151|154.805|119.275|0.95|1.30 |
| perf-layered-l|158.005|207.314|542.906|0.29|0.38 |
| perf-layered-m|103.167|138.169|323.452|0.32|0.43 |
| perf-layered-s|55.779|73.303|133.821|0.42|0.55 |
| perf-mixed-m|91.219|170.705|81.483|1.12|2.09 |
| perf-wideflat-m|524.136|646.370|277.188|1.89|2.33 |
| **TOTAL** | **1149.520** | **1535.362** | **1625.286** | **0.71** | **0.94** |

---

## Run 2026-10-05T18:09:49Z (engine=twopi)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| engine | twopi |
| date | 2026-10-05T18:09:49Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|37.956|51.453|71.482|0.53|0.72 |
| perf-clusters-m|17.070|22.550|27.014|0.63|0.83 |
| perf-crossings-l|22.046|31.053|27.221|0.81|1.14 |
| perf-crossings-m|18.098|24.916|21.724|0.83|1.15 |
| perf-htmltables-m|101.042|143.369|115.722|0.87|1.24 |
| perf-layered-l|131.879|176.412|529.356|0.25|0.33 |
| perf-layered-m|88.245|117.770|317.751|0.28|0.37 |
| perf-layered-s|48.985|65.908|131.837|0.37|0.50 |
| perf-mixed-m|83.884|160.017|80.367|1.04|1.99 |
| perf-wideflat-m|246.866|337.688|271.226|0.91|1.25 |
| **TOTAL** | **796.071** | **1131.136** | **1593.700** | **0.50** | **0.71** |

---

## Run 2026-10-05T18:10:33Z (engine=dot)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| engine | dot |
| date | 2026-10-05T18:10:33Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|897.078|1816.006|1050.958|0.85|1.73 |
| perf-clusters-m|215.180|420.183|260.612|0.83|1.61 |
| perf-crossings-l|613.287|622.174|886.559|0.69|0.70 |
| perf-crossings-m|388.529|410.435|559.605|0.69|0.73 |
| perf-htmltables-m|226.176|333.503|305.093|0.74|1.09 |
| perf-layered-l|519.097|927.343|791.563|0.66|1.17 |
| perf-layered-m|421.456|802.474|578.950|0.73|1.39 |
| perf-layered-s|212.448|418.241|292.628|0.73|1.43 |
| perf-mixed-m|315.775|468.767|548.775|0.58|0.85 |
| perf-wideflat-m|231.910|350.830|292.133|0.79|1.20 |
| **TOTAL** | **4040.936** | **6569.956** | **5566.876** | **0.73** | **1.18** |

---

## Run 2026-10-07T02:23:07Z (engine=neato)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-34-generic |
| taskset cores | 2,3 |
| engine | neato |
| date | 2026-10-07T02:23:07Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=-1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|14147.090|22569.158|14033.614|1.01|1.61 |
| perf-clusters-m|2286.034|3774.538|2255.377|1.01|1.67 |
| perf-crossings-l|82.769|161.795|83.470|0.99|1.94 |
| perf-crossings-m|62.949|118.302|63.631|0.99|1.86 |
| perf-htmltables-m|31963.354|36277.847|31194.344|1.02|1.16 |
| perf-layered-l|25819.689|42446.941|25539.015|1.01|1.66 |
| perf-layered-m|16992.323|28050.443|16875.692|1.01|1.66 |
| perf-layered-s|6876.018|11766.365|6857.723|1.00|1.72 |
| perf-mixed-m|9993.941|11958.967|9712.964|1.03|1.23 |
| perf-wideflat-m|11731.535|17062.664|8988.484|1.31|1.90 |
| **TOTAL** | **119955.702** | **174187.020** | **115604.314** | **1.04** | **1.51** |

---

## Run 2026-10-17T10:42:48Z (engine=fdp)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-38-generic |
| taskset cores | 2,3 |
| engine | fdp |
| date | 2026-10-17T10:42:48Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|782.284|1178.872|816.896|0.96|1.44 |
| perf-clusters-m|351.388|504.117|373.391|0.94|1.35 |
| perf-crossings-l|1426.738|2813.828|2897.753|0.49|0.97 |
| perf-crossings-m|992.793|2018.049|2026.745|0.49|1.00 |
| perf-htmltables-m|93609.998|214040.799|288559.886|0.32|0.74 |
| perf-layered-l|201161.500|424967.818|685699.189|0.29|0.62 |
| perf-layered-m|126044.346|264521.940|406252.934|0.31|0.65 |
| perf-layered-s|58781.863|122701.864|164154.759|0.36|0.75 |
| perf-mixed-m|37492.045|85970.518|110828.017|0.34|0.78 |
| perf-wideflat-m|44575.442|110226.860|130433.183|0.34|0.85 |
| **TOTAL** | **565218.397** | **1228944.665** | **1792042.753** | **0.32** | **0.69** |

---

## Run 2026-10-17T16:41:23Z (engine=circo)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-38-generic |
| taskset cores | 2,3 |
| engine | circo |
| date | 2026-10-17T16:41:23Z |
| DEV-TIER skip | perf-clusters-l perf-crossings-l perf-clusters-m perf-crossings-m perf-layered-l perf-layered-m perf-layered-s (NOT measured in this run; the close-bar run for this engine covers them) |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-htmltables-m|336.003|538.673|677.009|0.50|0.80 |
| perf-mixed-m|60.564|143.690|124.824|0.49|1.15 |
| **TOTAL** | **396.567** | **682.363** | **801.833** | **0.49** | **0.85** |

---

## Run 2026-10-17T17:29:43Z (engine=sfdp)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-38-generic |
| taskset cores | 4,5 |
| engine | sfdp |
| date | 2026-10-17T17:29:43Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|582.310|864.923|562.845|1.03|1.54 |
| perf-clusters-m|244.754|360.416|240.655|1.02|1.50 |
| perf-crossings-l|61.124|90.813|65.509|0.93|1.39 |
| perf-crossings-m|47.727|71.093|52.017|0.92|1.37 |
| perf-htmltables-m|633.081|929.674|602.396|1.05|1.54 |
| perf-layered-l|1100.573|1718.461|965.912|1.14|1.78 |
| perf-layered-m|804.804|1244.068|724.341|1.11|1.72 |
| perf-layered-s|485.626|741.376|450.086|1.08|1.65 |
| perf-mixed-m|416.515|631.259|410.277|1.02|1.54 |
| perf-wideflat-m|2124.332|3497.229|1426.187|1.49|2.45 |
| **TOTAL** | **6500.846** | **10149.312** | **5500.225** | **1.18** | **1.85** |

---

## Run 2026-10-17T17:54:01Z (engine=circo)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-38-generic |
| taskset cores | 2,3 |
| engine | circo |
| date | 2026-10-17T17:54:01Z |
| DEV-TIER skip | perf-clusters-l perf-crossings-l perf-clusters-m perf-crossings-m perf-layered-l perf-layered-m perf-layered-s (NOT measured in this run; the close-bar run for this engine covers them) |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-xs|263.077|633.612|1416.635|0.19|0.45 |
| perf-crossings-xs|67.037|131.097|257.074|0.26|0.51 |
| perf-htmltables-m|348.911|541.910|687.303|0.51|0.79 |
| perf-layered-xs|3883.050|9752.059|24395.602|0.16|0.40 |
| perf-mixed-m|60.356|143.042|130.239|0.46|1.10 |
| **TOTAL** | **4622.431** | **11201.720** | **26886.853** | **0.17** | **0.42** |

---

## Run 2026-10-17T18:24:43Z (engine=patchwork)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-38-generic |
| taskset cores | 2,3 |
| engine | patchwork |
| date | 2026-10-17T18:24:43Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|20.637|27.964|20.175|1.02|1.39 |
| perf-clusters-m|11.699|14.122|11.787|0.99|1.20 |
| perf-clusters-xs|5.891|5.967|6.195|0.95|0.96 |
| perf-crossings-l|9.964|12.064|8.299|1.20|1.45 |
| perf-crossings-m|8.972|10.720|8.008|1.12|1.34 |
| perf-crossings-xs|3.967|5.220|5.347|0.74|0.98 |
| perf-htmltables-m|61.805|87.828|64.418|0.96|1.36 |
| perf-layered-l|27.004|37.816|27.567|0.98|1.37 |
| perf-layered-m|22.572|28.782|21.820|1.03|1.32 |
| perf-layered-s|16.043|20.791|16.402|0.98|1.27 |
| perf-layered-xs|6.887|8.129|7.317|0.94|1.11 |
| perf-mixed-m|20.727|28.043|21.435|0.97|1.31 |
| perf-wideflat-m|69.736|96.411|64.565|1.08|1.49 |
| **TOTAL** | **285.904** | **383.857** | **283.335** | **1.01** | **1.35** |

---

## Run 2026-10-17T18:25:22Z (engine=sfdp)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-38-generic |
| taskset cores | 2,3 |
| engine | sfdp |
| date | 2026-10-17T18:25:22Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|393.159|583.703|376.167|1.05|1.55 |
| perf-clusters-m|167.701|242.705|162.767|1.03|1.49 |
| perf-clusters-xs|19.798|27.986|20.527|0.96|1.36 |
| perf-crossings-l|42.665|63.453|46.727|0.91|1.36 |
| perf-crossings-m|34.751|50.204|37.175|0.93|1.35 |
| perf-crossings-xs|8.638|10.054|9.744|0.89|1.03 |
| perf-htmltables-m|433.832|642.641|410.088|1.06|1.57 |
| perf-layered-l|746.005|1185.576|664.724|1.12|1.78 |
| perf-layered-m|543.993|835.906|493.503|1.10|1.69 |
| perf-layered-s|332.556|498.517|308.677|1.08|1.62 |
| perf-layered-xs|66.624|93.941|64.526|1.03|1.46 |
| perf-mixed-m|282.240|430.711|276.041|1.02|1.56 |
| perf-wideflat-m|1446.855|2367.767|957.561|1.51|2.47 |
| **TOTAL** | **4518.817** | **7033.164** | **3828.227** | **1.18** | **1.84** |

---

## Run 2026-10-17T18:31:05Z (engine=neato)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-38-generic |
| taskset cores | 2,3 |
| engine | neato |
| date | 2026-10-17T18:31:05Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|13776.728|21489.178|14002.796|0.98|1.53 |
| perf-clusters-m|2214.676|3552.382|2241.943|0.99|1.58 |
| perf-clusters-xs|65.994|112.420|63.690|1.04|1.77 |
| perf-crossings-l|80.660|154.026|82.059|0.98|1.88 |
| perf-crossings-m|59.694|113.740|62.401|0.96|1.82 |
| perf-crossings-xs|9.200|13.275|9.474|0.97|1.40 |
| perf-htmltables-m|31515.468|35422.346|31206.642|1.01|1.14 |
| perf-layered-l|25130.798|40297.104|25491.409|0.99|1.58 |
| perf-layered-m|16600.103|26803.970|16879.395|0.98|1.59 |
| perf-layered-s|6742.523|11250.152|6852.700|0.98|1.64 |
| perf-layered-xs|395.229|680.926|393.841|1.00|1.73 |
| perf-mixed-m|9747.334|11528.339|9629.787|1.01|1.20 |
| perf-wideflat-m|9790.828|13670.539|9021.812|1.09|1.52 |
| **TOTAL** | **116129.235** | **165088.397** | **115937.949** | **1.00** | **1.42** |

---

## Run 2026-10-17T20:37:42Z (engine=sfdp)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-38-generic |
| taskset cores | 2,3 |
| engine | sfdp |
| date | 2026-10-17T20:37:42Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|309.644|430.317|384.927|0.80|1.12 |
| perf-clusters-m|128.269|180.329|165.663|0.77|1.09 |
| perf-clusters-xs|17.976|21.712|22.022|0.82|0.99 |
| perf-crossings-l|37.613|55.822|47.241|0.80|1.18 |
| perf-crossings-m|29.755|43.300|37.303|0.80|1.16 |
| perf-crossings-xs|8.330|9.195|9.992|0.83|0.92 |
| perf-htmltables-m|350.326|489.831|403.082|0.87|1.22 |
| perf-layered-l|576.000|872.290|647.225|0.89|1.35 |
| perf-layered-m|416.643|601.193|482.868|0.86|1.25 |
| perf-layered-s|316.643|448.240|395.125|0.80|1.13 |
| perf-layered-xs|59.211|78.887|70.723|0.84|1.12 |
| perf-mixed-m|234.686|333.054|272.223|0.86|1.22 |
| perf-wideflat-m|986.943|1404.057|952.637|1.04|1.47 |
| **TOTAL** | **3472.039** | **4968.227** | **3891.031** | **0.89** | **1.28** |

---

## Run 2026-10-17T20:39:39Z (engine=patchwork)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-38-generic |
| taskset cores | 2,3 |
| engine | patchwork |
| date | 2026-10-17T20:39:39Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|20.523|26.973|20.536|1.00|1.31 |
| perf-clusters-m|24.376|33.046|26.014|0.94|1.27 |
| perf-clusters-xs|12.741|12.850|11.716|1.09|1.10 |
| perf-crossings-l|14.451|19.959|12.022|1.20|1.66 |
| perf-crossings-m|10.419|14.203|9.369|1.11|1.52 |
| perf-crossings-xs|5.946|5.817|5.857|1.02|0.99 |
| perf-htmltables-m|76.461|107.597|80.272|0.95|1.34 |
| perf-layered-l|32.362|41.832|30.023|1.08|1.39 |
| perf-layered-m|24.981|32.502|23.518|1.06|1.38 |
| perf-layered-s|17.314|21.413|17.123|1.01|1.25 |
| perf-layered-xs|6.981|8.246|8.049|0.87|1.02 |
| perf-mixed-m|24.955|31.280|22.166|1.13|1.41 |
| perf-wideflat-m|78.531|101.049|66.064|1.19|1.53 |
| **TOTAL** | **350.041** | **456.767** | **332.729** | **1.05** | **1.37** |

---

## Run 2026-12-15T13:24:02Z (engine=dot)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-48-generic |
| taskset cores | 2,3 |
| engine | dot |
| date | 2026-12-15T13:24:02Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|1609.802|2723.062|2859.732|0.56|0.95 |
| perf-clusters-m|418.948|690.450|658.982|0.64|1.05 |
| perf-clusters-xs|31.829|44.642|38.725|0.82|1.15 |
| perf-crossings-l|347.638|469.243|2285.177|0.15|0.21 |
| perf-crossings-m|234.550|328.785|1419.674|0.17|0.23 |
| perf-crossings-xs|14.630|16.918|15.748|0.93|1.07 |
| perf-htmltables-m|527.550|718.196|766.288|0.69|0.94 |
| perf-layered-l|1039.733|1620.251|2145.262|0.48|0.76 |
| perf-layered-m|808.211|1357.257|1531.285|0.53|0.89 |
| perf-layered-s|427.024|722.416|755.427|0.57|0.96 |
| perf-layered-xs|62.719|103.167|75.736|0.83|1.36 |
| perf-mixed-m|626.946|825.668|1461.936|0.43|0.56 |
| perf-wideflat-m|583.936|825.029|727.748|0.80|1.13 |
| **TOTAL** | **6733.516** | **10445.084** | **14741.720** | **0.46** | **0.71** |

---

## Run 2026-12-16T02:45:13Z (engine=dot)

| item | value |
|---|---|
| CPU | AMD Ryzen AI 9 H 365 w/ Radeon 880M |
| cores | 20 |
| governor | powersave (noise source — min-of-5 interleaved is the mitigation) |
| kernel | 7.0.0-48-generic |
| taskset cores | 2,3 |
| engine | dot |
| date | 2026-12-16T02:45:13Z |
| timing note | single-file spread up to ~40% under powersave was observed; the ~10% acceptance applies to TOTALS only. kernel.perf_event_paranoid=1 (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |

| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |
|---|---|---|---|---|---|
| perf-clusters-l|1562.139|2661.534|2853.599|0.55|0.93 |
| perf-clusters-m|425.325|712.563|725.201|0.59|0.98 |
| perf-clusters-xs|31.120|45.259|44.027|0.71|1.03 |
| perf-crossings-l|422.638|588.240|3125.412|0.14|0.19 |
| perf-crossings-m|267.936|361.624|1736.543|0.15|0.21 |
| perf-crossings-xs|14.831|16.651|15.816|0.94|1.05 |
| perf-htmltables-m|561.744|767.430|1106.204|0.51|0.69 |
| perf-layered-l|1128.531|1734.596|2891.868|0.39|0.60 |
| perf-layered-m|874.983|1443.254|1889.830|0.46|0.76 |
| perf-layered-s|479.416|762.678|930.584|0.52|0.82 |
| perf-layered-xs|63.297|102.694|82.921|0.76|1.24 |
| perf-mixed-m|613.950|827.996|2072.486|0.30|0.40 |
| perf-wideflat-m|646.776|912.209|838.408|0.77|1.09 |
| **TOTAL** | **7092.686** | **10936.728** | **18312.899** | **0.39** | **0.60** |
