# Madencilik Referans Test Verileri (v1)

Bu klasör, `hiposantr` Rust madencilik kodunu (`Mc`, ZBZ, GK, Aki–Utsu `b` ve Shi–Bolt `σb`) bağımsız olarak doğrulamak için Python standart kütüphanesiyle (`SEED=20260206`) üretilmiş CSV girdilerini ve JSON beklenen sonuçlarını içerir.

## Yeniden Üretim
`python tests/fixtures/mining/generate.py` komutu tüm CSV/JSON dosyalarını deterministik olarak yeniden üretir (ek paket gerektirmez; iki koşu bit-düzeyinde özdeştir).

## Dosyalar ve Toleranslar
- `case_a_b1_0.csv` / `_expected.json`: Bilinen `b=1.0`, `Mc=2.5`, `N=1850` (`N_tam=1500`). Beklenen: `|Mc_hat - Mc| <= 0.2`, `|b_hat - b| <= 2σb`, formül eşleşmesi `1e-6`; 300 bootstrap ve OLS ile ikinci kontrol.
- `case_b_b0_8.csv` / `_expected.json`: Bilinen `b=0.8`, `Mc=3.0`, `N=1850` (`N_tam=1500`). Aynı tolerans ve ikinci kontroller.
- `case_c_bg_aftershock.csv` / `_expected.json`: `N=120` arka plan + 2 ana şok/artçı kataloğu, gerçek ebeveynler kayıtlı. Hedef: ZBZ `F1 >= 0.85` (referans `1.0`), `log10(η)` toleransı `1e-6`; GK `F1` ayrıca raporlanır.
- `case_d_hand_check.csv` / `_expected.json`: Elle kontrol edilebilir 6 olay (`b=1.0`, `q=0.5`, `d_f=1.6`); tüm `(i,j)` için `T`, `R`, `η` ve hem `M<6.5` hem `M>=6.5` GK kararları yazılıdır (bağıl tolerans `1e-7`, GK `1e-6`).
- `case_e_insufficient.csv` / `_expected.json`: `N=25 < 30`; beklenen sonuç `yetersiz veri` (`Mc=None`, `b` maskeli, ZBZ yok).
- `etas.csv`: `generate_etas.py` ile üretilen, aile etiketli sentetik ETAS + Poisson kataloğu (`SEED=20260206`, dönemsel `Mc=4.5` ve `2.5`). Parametreler ve kaynakları betiğin başında.
- `turkey_2023_02_06_08_reference.json`: Gerçek `tests/fixtures/turkey_2023_02_06_08.geojson` üzerinde hesaplanan `b` ve `Mc` (**yalnızca referans, gerçek değer değil**). Tek ölçek `mb` (`N=259`) ve karışık (`N=316`) ayrı verilir.

## Case A'da Gerçek `Mc=2.5` İken Tahminin `2.7` Çıkma Nedeni
- **MAXC+0.2 (`2.7`):** Sentetik katalogda `M >= 2.5` tam, `M < 2.5` hızla sönümlü olduğu için histogram tepesi tam `2.5`'te oluşur; `+0.2` düzeltmesiyle `2.5 + 0.2 = 2.7` çıkar (`|2.7 - 2.5| = 0.2 <= 0.2`).
- **MBS (`2.7`):** Sonlu örneklem dalgalanması nedeniyle `M_co=2.5` ve `2.6`'da 6-nokta ortalaması ile `b_hat` farkı `1σb` sınırını hafifçe aşar; kararlılık ilk kez `2.7`'de sağlanır (`|2.7 - 2.5| = 0.2 <= 0.2`).

## Kesinleştirilmiş Kurallar (`docs/madencilik.md` §§1–2)
- **MAXC:** `0.1` kutular (`round(m*10)/10`), eşit tepede en büyük `m` (ZMAP7 `calc_McMaxCurvature.m`).
- **MBS:** `min(mag)` başlangıcı ve 6-noktada adım başı `N >= 5` (`proje kararı`).
- **ZBZ:** Jülyen yılı (`365.25` gün), katı `t_i < t_j`, `r_ij = max(r_ham, 1e-3 km)` (`proje kararı`), `η₀` referansı `0.5` kutulu `[1,2,1]/4` yumuşatılmış iki tepe arası çukurdur. Uygulama artık Gauss karışımı kullanır (`docs/madencilik.md` §2), vaka C'de iki kural aynı etiketleri verir.
- **GK:** Azalan `(-mag, t_utc_s)` sırada artçılar tekrar ana şok olamaz (van Stiphout et al. 2012; OpenQuake HMTK); katı `M_j < M_i`, `0 <= dt <= T(M_i)`, `r <= L(M_i)` (`proje kararı`).
