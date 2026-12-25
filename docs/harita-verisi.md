# Harita Verisi Kaynak Karşılaştırması

Durum etiketleri: **[test edildi]** (HTTP HEAD/içerik doğrulandı), **[belgelendi]** (resmi doküman), **[bilinmiyor]** (doğrulanamadı).

## 1. Kıyı Şeritleri ve Ülke Sınırları
- **Natural Earth 1:50m (Kıyı + Sınır)**
  - Resmi URL: https://www.naturalearthdata.com/ (ayna: https://github.com/nvkelso/natural-earth-vector) [test edildi]
  - Lisans: Public Domain — *"All versions of Natural Earth raster + vector map data found on this website are in the public domain."* (https://www.naturalearthdata.com/about/terms-of-use/) [test edildi]
  - Format & Boyut: GeoJSON — `ne_50m_coastline.geojson` 1,56 MB (1.640.858 B), `ne_50m_admin_0_countries.geojson` 2,94 MB (3.083.490 B) [test edildi]
  - Türkiye kapsamı: Tam (orta ölçek, 3B küre/bölgesel görünüm için yeterli) [belgelendi]
  - Uygulamaya gömme & Atıf: **Evet**; atıf zorunlu değil (isteğe bağlı: "Made with Natural Earth") [test edildi]
- **Natural Earth 1:10m (Kıyı)**
  - Resmi URL / Lisans: Aynı (Public Domain) [test edildi]
  - Format & Boyut: GeoJSON — `ne_10m_coastline.geojson` 9,64 MB (10.110.735 B) [test edildi]
  - Türkiye kapsamı: Yüksek detay (Ege/Akdeniz adaları dahil) [belgelendi]
  - Uygulamaya gömme & Atıf: **Evet**; atıf zorunlu değil [test edildi]

## 2. Diri Faylar
- **GEM Global Active Faults Database (GAF-DB)**
  - Resmi URL: https://github.com/GEMScienceTools/gem-global-active-faults [test edildi]
  - Lisans: CC BY-SA 4.0 — *"The dataset is freely and publicly available here, under a Creative Commons attribution sharealike license."* (https://github.com/GEMScienceTools/gem-global-active-faults/blob/master/README.md) [test edildi]
  - Format & Boyut: GeoJSON — `gem_active_faults_harmonized.geojson` 10,13 MB (10.622.730 B) [test edildi]
  - Türkiye kapsamı: Tam (KAF, DAF, Ege grabenleri dahil; küresel derleme) [belgelendi]
  - Uygulamaya gömme & Atıf: **Evet** (ShareAlike: veri üzerinde türev yapılırsa CC BY-SA 4.0 ile paylaşılmalı); GEM GAF-DB (Styron & Pagani, 2020) atfı zorunlu [belgelendi]
- **MTA Türkiye Diri Fay Haritası**
  - Resmi URL: https://www.mta.gov.tr/v3.0/hizmetler/yenilenmis-diri-fay-haritalari [belgelendi]
  - Lisans: Telifli / Kısıtlı — *"Haritanın tamamı veya bir kısmı, MTA Genel Müdürlüğü'nün yazılı izni alınmaksızın... çoğaltılamaz, dağıtılamaz... ticari amaçla kullanılamaz."* (https://www.mta.gov.tr/v3.0/hizmetler/yenilenmis-diri-fay-haritalari) [belgelendi]
  - Format & Boyut: SHP / KMZ (1:25.000); doğrudan HEAD ölçülemedi [bilinmiyor]
  - Türkiye kapsamı: En yüksek yerel doğruluk (1:25.000) [belgelendi]
  - Uygulamaya gömme & Atıf: **Hayır** (yazılı izin olmadan dağıtılamaz); kaynakça zorunlu [belgelendi]

## 3. Levha Sınırları
- **PB2002 (Peter Bird 2003 / fraxen tectonicplates)**
  - Resmi URL: https://github.com/fraxen/tectonicplates [test edildi]
  - Lisans: ODC-By 1.0 — *"This collection is made available under the Open Data Commons Attribution License: http://opendatacommons.org/licenses/by/1.0/"* (https://github.com/fraxen/tectonicplates/blob/master/README.md) [belgelendi]
  - Format & Boyut: GeoJSON — `PB2002_boundaries.json` 221 KB (226.378 B), `PB2002_plates.json` 320 KB (327.718 B) [test edildi]
  - Türkiye kapsamı: Tam (Anadolu, Avrasya, Arap, Afrika sınırları) [belgelendi]
  - Uygulamaya gömme & Atıf: **Evet**; Peter Bird (2003) ve Hugo Ahlenius / Nordpil atfı zorunlu [belgelendi]

## 4. Opsiyonel Yükselti / Kabartma
- **Natural Earth 50m Shaded Relief (`HYP_50M_SR`)**
  - Resmi URL / Lisans: https://www.naturalearthdata.com/ — Public Domain (yukarıdaki alıntı) [test edildi]
  - Format & Boyut: GeoTIFF (ZIP) — `HYP_50M_SR.zip` 47,56 MB (49.874.140 B) [test edildi]
  - Türkiye kapsamı: Tam (küresel görsel kabartma, ham DEM değil); Gömme: **Evet**; Atıf: isteğe bağlı [test edildi]
- **ETOPO 2022 (60 arc-second)**
  - Resmi URL: https://www.ncei.noaa.gov/products/etopo-global-relief-model [belgelendi]
  - Lisans: ABD Kamu Malı — *"free and unrestricted"* (https://www.ncei.noaa.gov/products/etopo-global-relief-model) [belgelendi]
  - Format & Boyut: GeoTIFF — `ETOPO_2022_v1_60s_N90W180_surface.tif` 444,38 MB (465.969.062 B) [test edildi]
  - Türkiye kapsamı: Tam (~1,8 km grid, kara+batimetri); Gömme: **Evet** (uygulama için büyük, kırpılmalı); Atıf: NOAA NCEI (2022) DOI: 10.25921/fd45-gt74 [belgelendi]
- **GEBCO Gridded Bathymetry**
  - Resmi URL & Lisans: https://www.gebco.net/ — Public Domain — *"The GEBCO Grid and other GEBCO-derived information products are placed in the public domain and may be used free of charge."* (https://www.gebco.net/data_and_products/gridded_bathymetry_data/terms_of_use/) [belgelendi]
  - Format & Boyut: GeoTIFF/NetCDF (15 arc-sec); doğrudan HEAD ölçülemedi [bilinmiyor]; Türkiye: Tam; Gömme: **Evet** (kırpılmalı); Atıf: GEBCO Compilation Group zorunlu [belgelendi]

## Katman Başına Önerilen Kaynak
1. **Kıyı ve sınırlar:** Natural Earth 1:50m GeoJSON (~4,5 MB toplam; Public Domain, sıfır lisans yükü).
2. **Diri faylar:** GEM GAF-DB (`gem_active_faults_harmonized.geojson`, 10,13 MB; MTA izin gerektirdiği için gömülemez).
3. **Levha sınırları:** PB2002 (`PB2002_boundaries.json`, 221 KB; ODC-By 1.0, atıfla gömülebilir).
4. **Opsiyonel kabartma:** Natural Earth `HYP_50M_SR` (görsel doku, 47,6 MB) veya Türkiye'ye kırpılmış ETOPO 2022 60s (gerçek 3B yükselti).
