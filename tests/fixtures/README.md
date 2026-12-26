# USGS Test Verileri (hiposantr)

Kaynak: USGS FDSN Event Web Service (`User-Agent: deprem-dedektifi-fixtures/1.0`, 32 istek, 587 KB). Tum dosyalar degistirilmeden kaydedilmistir.

## Dosyalar
| Dosya | Kayit | Cekim (UTC) | SHA-256 |
|---|---:|---|---|
| `turkey_2023_02_06_08.geojson` | 316 | 2026-12-23T15:27:08Z | `e98bc894d50714e441596da222aa22764c086d8328cf48e6f44894e0056241a0` |
| `turkey_1999_08_17_19.geojson` | 74 | 2026-12-23T15:27:12Z | `92c7dc9cc5071594f92ff9ab518e1b3d82d0bffa67e283c2a4979b4db727ae03` |
| `turkey_1999_08_12.geojson` | 392 | 2026-12-27 | `a6b01f3bd040613f58e71c9ea67341dfc547207064d8e969100b1f50a3c65fc5` |
| `world_1960_m6.geojson` | 136 | 2026-12-23T15:27:14Z | `3c850b9bd14954160092d4b4f5fc753373053631558ca794c8b70f0cad29bdb7` |
| `empty.geojson` | 0 | 2026-12-23T15:27:16Z | `2b1e61ee5d235602124d24a93ff807b37849e3c3bbbf16ef3adb266caa1077c4` |
| `edge_cases.geojson` | 300 | 2026-12-23T15:27:17Z | `411b4779e6f1506853f98654f12270ff596db3bdc50fed0826b78ff374184772` |

## Tam URL'ler
- `turkey_2023_02_06_08.geojson`: `https://earthquake.usgs.gov/fdsnws/event/1/query?format=geojson&starttime=2023-02-06T00:00:00&endtime=2023-02-08T23:59:59&minlatitude=35&maxlatitude=43&minlongitude=25&maxlongitude=46`
- `turkey_1999_08_17_19.geojson`: `https://earthquake.usgs.gov/fdsnws/event/1/query?format=geojson&starttime=1999-08-17T00:00:00&endtime=1999-08-19T23:59:59&minlatitude=35&maxlatitude=43&minlongitude=25&maxlongitude=46`
- `turkey_1999_08_12.geojson`: `https://earthquake.usgs.gov/fdsnws/event/1/query?format=geojson&eventtype=earthquake&starttime=1999-08-17T00:00:00.000Z&endtime=1999-12-31T23:59:59.999Z&minlatitude=35&maxlatitude=43&minlongitude=25&maxlongitude=46&limit=20000`
- `world_1960_m6.geojson`: `https://earthquake.usgs.gov/fdsnws/event/1/query?format=geojson&starttime=1960-01-01T00:00:00&endtime=1960-12-31T23:59:59&minmagnitude=6`
- `empty.geojson`: `https://earthquake.usgs.gov/fdsnws/event/1/query?format=geojson&starttime=2023-02-06T00:00:00&endtime=2023-02-06T00:01:00&minmagnitude=9.9`
- `edge_cases.geojson`: `https://earthquake.usgs.gov/fdsnws/event/1/query?format=geojson&starttime=2024-06-03T12:00:00&endtime=2024-06-04T12:00:00&limit=300`

## Uc Durumlar (Edge Cases)
- `edge_cases.geojson`: 15 negatif derinlik, deprem disi turler (`explosion`, `quarry blast`); `null` mag ve `null` depth bu dosyada yok.
- `turkey_1999_08_17_19.geojson`: 1 adet `null` mag icerir. Hicbir dosyada `null` depth bulunmadi.

## Yillik /count (Dunya, M>=4.5, 2000-2026)
URL sablonu: `https://earthquake.usgs.gov/fdsnws/event/1/count?format=geojson&starttime={Y}-01-01T00:00:00&endtime={Y}-12-31T23:59:59&minmagnitude=4.5` (Cekim: 2026-12-23T15:28:11Z..53Z)
Tum 27 yil HTTP 200 dondu; hata veren veya 20000 sinirini asan yil yok (en yuksek: 2011 = 9584).
| Yil | Sayi | Yil | Sayi | Yil | Sayi | Yil | Sayi | Yil | Sayi |
|---|---:|---|---:|---|---:|---|---:|---|---:|
| 2000 | 5010 | 2006 | 7075 | 2012 | 7189 | 2018 | 7571 | 2024 | 6397 |
| 2001 | 4680 | 2007 | 7274 | 2013 | 7211 | 2019 | 7211 | 2025 | 8560 |
| 2002 | 4963 | 2008 | 6307 | 2014 | 8333 | 2020 | 6510 | 2026 | 7713 |
| 2003 | 5135 | 2009 | 6054 | 2015 | 7153 | 2021 | 8959 | | |
| 2004 | 6183 | 2010 | 7214 | 2016 | 7440 | 2022 | 7766 | | |
| 2005 | 7878 | 2011 | 9584 | 2017 | 6372 | 2023 | 7651 | | |

## Gozlenen Alan Tipleri ve Null Degerler
- Null olmayan `str`: `code`, `detail`, `ids`, `net`, `place`, `sources`, `status`, `title`, `type`, `types`, `url`
- Null olmayan `int`: `sig`, `time`, `tsunami`, `updated`
- Nullable `str`: `alert`, `magType` | Her zaman `null`: `tz`
- Nullable `int`: `felt`, `nst` | Nullable `float`/`int`: `cdi`, `dmin`, `gap`, `mag`, `mmi`, `rms`
- `geometry.coordinates[2]` (depth): `float` veya `int` (negatif degerler goruldu, `null` gorulmedi)
