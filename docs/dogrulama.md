# M5 doğrulama raporu

27 Aralık 2026. Sayılar şu komutlarla yeniden üretilir:

```sh
cargo test mine -- --nocapture
cargo test --release performance -- --ignored --nocapture
cargo test --release frame_time -- --ignored --nocapture
# PowerShell; klasöre sentetik katalog yazar
$env:HIPOSANTR_OLCUM="C:\olcum\Hiposantr"; $env:HIPOSANTR_OLAY="1000000"
cargo test --release ingest_rate -- --ignored --nocapture
```

## Özet

| Ölçüt | Hedef | Sonuç |
|---|---|---|
| Mc hatası | ≤ 0,2 | Tuttu (0,1 ve 0,2) |
| b hatası, N ≥ 500 | ≤ 2σb | Tuttu |
| ZBZ F1, 1. dönem | ≥ 0,85 | Tuttu (0,90) |
| ZBZ F1, 2. dönem | ≥ 0,85 | **Tutmadı (0,75)** |
| Python referansıyla aynı ZBZ ve GK sonucu | birebir | Tuttu |
| Kahramanmaraş 2023'te iki büyük şokun ayrımı | incelenmeli | **Yapılamadı** |
| İzmit–Düzce 1999, olay sırası | incelenmeli | Doğrulandı |
| İzmit–Düzce 1999, bölgesel b değişimi | incelenmeli | **Sonuç çıkmadı, veri yetersiz** |

## Sentetik ETAS kataloğu

Parametreler Zaliapin ve Ben-Zion (2013), Ek D.3'ten alındı, üretim betiği `tests/fixtures/mining/generate_etas.py`. Bir deprem, örneklemde aynı aileden daha eski bir deprem varsa kümelenmiş sayılır.

| Dönem | Gerçek Mc | Bulunan Mc | b ± σb | N | log10 η₀ | ZBZ F1 | GK F1 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 4,5 | 4,4 | 0,99 ± 0,03 | 993 | −3,86 | 0,90 | 0,82 |
| 2 | 2,5 | 2,7 | 1,05 ± 0,04 | 683 | −4,21 | 0,75 | 0,74 |

### η₀ kuralı neden değişti

Şartnamedeki ilk kural (0,5 genişlikli histogramda iki tepe arası çukur) 1. dönemde F1 = 0,74 verdi. Kural, dağılımın sol kanadındaki küçük bir dalgalanmayı çukur saydı. Makalede kullanılan Gauss karışımı aynı dönemde 0,90 verdi ve onun yerine geçti.

### 2. dönem neden tutmuyor

Mc = 2,5 ile bütün olası eşikler tek tek denendi. d_f = 1,6 iken ulaşılabilen en yüksek F1 0,84, yani hedefi hiçbir eşik tutturmuyor. Bu dönemde küçük artçılar ana şoktan uzağa ve geç düştüğü için arka planla karışıyor. Karışım kuralının hataları çoğunlukla aynı yönde: kümelenmiş dedikleri %95 dolayında doğru, ama gerçek kümelenmişlerin yaklaşık %40'ını kaçırıyor. Makale de uzak ve geç tetiklenen depremlerin istatistiksel olarak ayırt edilemediğini belirtiyor.

### Kümesiz kataloglar

Hiç küme içermeyen rastgele kataloglarda N = 300 ve 700 için 24 denemenin hiçbirinde çukur bulunmadı. N = 100 için 12 denemenin 4'ünde yanlışlıkla bulundu. Küçük örneklerde kümeleme sonucuna temkinli bakılmalı.

## Gerçek diziler

Veri: `tests/fixtures` altındaki kayıtlı USGS yanıtları. Büyüklük türleri karıştırılmadan ayrı ayrı incelendi.

| Dizi ve pencere (UTC) | Tür | N | Mc | b ± σb (M≥Mc) | ZBZ | GK |
|---|---|---:|---:|---:|---|---|
| Kahramanmaraş, 6–8 Şubat 2023 | mb | 259 | 4,3 ± 0,12 | 1,40 ± 0,10 (191) | çukur belirsiz | 156 / 191 kümelenmiş |
| | mwr | 43 | 4,4 ± 0,22 | yetersiz veri (25) | – | – |
| | mww | 14 | yetersiz veri | – | – | – |
| İzmit–Düzce, 17 Ağustos – 31 Aralık 1999 | mb | 156 | 4,5 ± 0,20 | yetersiz veri (36) | – | – |
| | md | 125 | 3,2 ± 0,06 | yetersiz veri (48) | – | – |
| Düzce depreminden önce | mb | 99 | belirsiz | – | – | – |
| | md | 94 | 3,2 ± 0,18 | yetersiz veri (29) | – | – |
| Düzce depremi ve sonrası | mb | 57 | 4,0 ± 0,07 | yetersiz veri (46) | – | – |
| | md | 31 | 3,4 ± 0,13 | yetersiz veri (6) | – | – |
| Batı (30,51° D'nin batısı) | mb | 55 | belirsiz | – | – | – |
| | md | 79 | belirsiz | – | – | – |
| Doğu | mb | 101 | 4,0 ± 0,10 | 1,18 ± 0,12 (78), kaba | çukur belirsiz | 70 / 78 kümelenmiş |
| | md | 46 | 3,4 ± 0,13 | yetersiz veri (10) | – | – |

- **Kahramanmaraş:** M7,8 ve M7,5 depremleri mww türünde ve o türde yalnız 14 kayıt var, bu yüzden iki şok ayrılamıyor. mb örnekleminde ZBZ'nin çukur bulamaması beklenen bir şey: üç günlük pencerenin neredeyse tamamı artçı, ayrılacak bir arka plan yok. b = 1,40 literatürdeki yaklaşık 1'den yüksek. Tek türe ve ilk üç güne ait olduğu için bölgenin genel b-değeri gibi okunmamalı.
- **İzmit–Düzce:** 39,5–41,5° K, 28,5–32,5° D arası incelendi. Doğu–batı sınırı iki ana şokun dış merkezlerinin tam ortası. Bu alanı ve sınırı biz seçtik, literatürden alınmadı. Büyüklüğü olan mwc (6) ve mwb (2) kayıtları hesap için yetersiz.
  - **Olay sırası doğru:** İzmit (`usp0009d4z`, M7,6 mwc) 17 Ağustos 00:01:39, Düzce (`usp0009hev`, M7,2 mwc) 12 Kasım 16:57:19 UTC. Arada 87 gün var.
  - **Bölgesel b değişimi görülemedi:** Yalnız doğudaki mb örneklemi b hesabına yetiyor, o da kaba düzeyde. Batıda Mc kararsız olduğu için karşılaştıracak bir değer yok. Literatürdeki 0,6–0,8'e düşüş bu veriyle ne doğrulanır ne çürütülür. Daha küçük depremleri içeren bir katalog (örneğin AFAD ya da KOERI) gerekir.

## Performans

Release derlemesi, Intel Core i5-12450H, 32 GB RAM. Olaylar sentetik, ölçümler ekransız testten. Mimarideki hedefler 16 GB RAM'li ve tümleşik GPU'lu bilgisayar için yazılmıştı.

| Hedef | Sonuç |
|---|---|
| Süzme ve histogram p95 ≤ 500 ms | 5 ms (250 bin olay, yalnız hesap) |
| Seçim p95 ≤ 100 ms | 28 ms (250 bin olay, yalnız hesap) |
| 250 bin noktayla p95 kare ≤ 33 ms | Tuttu: 24 ms (Intel UHD), 23 ms (RTX 4060) |
| ≥ 5.000 olay/sn alım | Tuttu: 13.535 olay/sn (1 milyon olay, üç koşunun en kötüsü) |
| Tepe bellek ≤ 2 GiB | Tuttu: uygulama 0,8 GiB, yazma testi 0,8 GiB (1 milyon olay, üç koşunun en kötüsü) |

Arka planda kümeleme 10 bin olayda 0,2 sn, 40 bin olayda 2,8 sn sürdü. Süre olay sayısının karesiyle artar. Mc hata payı 40 bin olayda 0,35 sn sürdü.

- **Kare süresi:** Uygulamanın tamamı pencere açılmadan 1920×1080 çizildi, her karede GPU'nun bitmesi beklendi. 10 saniye ısınmadan sonra 60 saniye kamera döndürüldü. Bu sırada kümeleme arka planda çalıştı ve katalog 15 saniyede bir yenilendi. Ekrana sunma ve dikey eşitleme süresi dahil değil. Oynatma sırasında ölçülmedi.
- **Takılma:** En uzun tek kare 174 ms sürdü (iki ekran kartının en kötüsü). Nedeni ayrıca incelenmedi, katalog yenilenirken bütün noktaların yeniden hazırlanması olabilir.
- **Ölçümün düzelttikleri:** İlk ölçümde p95 53–61 ms, 1 milyon olayda tepe bellek 2,4 GiB çıktı. Tür sayıları ve büyük deprem işaretleri artık her karede değil, katalog değişince hesaplanıyor. Ham JSON da katalog okunurken belleğe alınmıyor, veritabanında duruyor.

### Gerçek katalogla deneme

Bu deneme yukarıdaki düzeltmelerden önce yapıldı.

27 Aralık 2026'da release sürümü boş bir klasörle açıldı ve USGS kataloğunu baştan indirdi.

- **İlk indirme:** 127 dilim ve 36.446 deprem yaklaşık 2 dakika 15 saniyede indi, başarısız dilim kalmadı. Veritabanı 12 MB.
- **Yeniden açılış:** Kayıtlı katalog en geç 5 saniyede ekrandaydı. Uygulama yalnız değişen kayıtları sordu, 1 kayıt geldi ve toplam değişmedi.
- **Boşta:** 10 saniyede 0,2 saniye işlemci süresi harcadı.
