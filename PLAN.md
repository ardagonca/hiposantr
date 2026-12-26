# Hiposantr — v1 uygulama planı

Windows 11’de tek geliştiricinin sürdürebileceği ücretsiz, sunucusuz Rust masaüstü uygulaması. 1900’den bugüne katalogları yerelde saklar ve depremleri gerçek derinlikte oynatır. Zaman imleci ilerlerken veya geri alınırken kümeler ve Mc eşiğine göre hesaplanan b-değeri birlikte değişir. Hiçbir ekran veya çıktı deprem tahmini iddiası taşımaz.

ZMAP7, MATLAB ile Mc, b ve küme analizi yapıyor. Pyrocko Sparrow 3B oynatma sunuyor. 23 Aralık 2026 tarihli proje araştırmasında bu işlevleri bir araya getiren ücretsiz yerel Rust uygulaması bulunmadı. Bu gözlem benzersizlik kanıtı değildir.

## Kapsam ve belge önceliği

- İlk katalog USGS’dir, AFAD ikinci kaynak olarak eklenecektir (aşağıda “Sonraki işler”). AFAD uç noktası testlerde yalnızca son yaklaşık 1.000 olayı (4,5 gün) döndürdü ve açık lisans metni bulunamadı. EMSC veri setleri atıfla CC BY 4.0 kapsamındadır. Veritabanının toplu kopyalanması önceden yazılı izin gerektirdiğinden EMSC ancak sonraki sürümlerde değerlendirilebilir. EMSC v1 kapsamı dışındadır.
- Kaynak sırası ve aşamalar için bu plan, uygulama ayrıntıları için [mimari](docs/mimari.md), yöntemler için [madencilik](docs/madencilik.md) §§0–2, 4, 7A.1, 7B’nin ilk iki dizisi ve §8 geçerlidir.
- v1 tek Rust paketi, eframe/egui + wgpu, DuckDB, izinli Parquet aktarımı, revizyon geçmişi, kıyı çizgileri, seçim, zaman oynatma ve aşağıdaki üç analizi kapsar.
- Derinlik kesiti ve fay çizgileri v1 sonrasına kalır. M3’teki bilgi kesiti (katalogun belirli bir tarihteki hali) bundan ayrıdır ve v1’dedir.
- Sürü, fay boyunca göç, FDR hız sapması ve bunların testleri v2’ye kalır. Erken uyarı, dalga biçimleri, otomatik ölçek dönüşümü, arazi, 3B fay düzlemleri, bulut, diğer platformlar ve gözlenmemiş revizyonların yeniden kurulması kapsam dışıdır.

## 23 Aralık 2026 ölçümleri

[USGS](https://earthquake.usgs.gov/fdsnws/event/1/) için Türkiye kutusu 35–43°K, 25–46°D. Sayılar kapasite planlaması içindir. Dönem sınırlarının ölçümde nasıl dahil edildiği doğrulanmadı. Toplam alma veya bunları sabit test sonucu yapma.

| Kapsam | 1900–1973 | 1973–2000 | 2000–ölçüm günü |
|---|---:|---:|---:|
| Türkiye, tüm büyüklükler | 765 | 24.220 | 11.464 |
| Türkiye, M≥4,5 | 652 | 907 | 1.339 |
| Dünya, M≥4,5 | 18.446 | 106.270 | Alınamadı |

- Büyük dünya sorguları 503 döndürdü. Yıl veya daha kısa dilim kullan. M≥4,5 yalnız ölçüm filtresidir, indirme alt sınırı ya da sabit Mc değildir.
- [AFAD](https://deprem.afad.gov.tr/apiv2/event/filter) 302 ile servisnet.afad.gov.tr adresine yönlendirdi. 22.12.2026 için 188 olay, en küçük M 0,6. Alanlar eventID, date, latitude, longitude, depth, magnitude, type, rms, location, province, district.
- [EMSC](https://www.seismicportal.eu/fdsnws/event/1/query) Türkiye için 06.02.2023 tarihinde 407 olay verdi, en küçük M 2,1.

## Ortak analiz sözleşmesi

- Tek bölge, dönem ve bilinen büyüklük türü için ΔM=0,1 kullan. Ham N<30 ise Mc yok, 30–49 için MAXC+0,2, N≥50 için ΔM_co=0,5 aralıklı MBS (iki uç dahil altı nokta) kullan. Kararlılık sağlanmazsa sonucu belirsiz göster.
- Her zaman önce Mc, sonra b hesapla. Mc yoksa veya belirsizse b hesaplama. Veri azsa sayı yerine “yetersiz veri” yaz. Gösterilen her sonuçta hata payını da göster.
- M≥Mc sonrasında N<50 ise b maskeli, 50–99 yalnız kaba tarama, N≥100 standart harita, N≥500 yüksek kesinlik sınıfıdır. Aki–Utsu b ile Shi–Bolt σb ve N birlikte gösterilir.
- Zaliapin–Ben-Zion (ZBZ) için yıl cinsinden zaman farkı, km cinsinden 2B episantr uzaklığı, q=0,5, d_f=1,6 ve aynı örneklemden hesaplanan b kullan. η₀ için log₁₀η dağılımındaki iki tepe arasındaki çukuru seç. b veya çukur belirlenemiyorsa ZBZ sonucu verme. Gardner–Knopoff (GK) aynı M≥Mc örnekleminde bağımsız karşılaştırmadır.
- Bunlar madencilik şartnamesinin proje varsayılanlarıdır. MBS, GK ve belirsizlik formüllerini oradan al. Ek bilimsel sabit uydurma. Aynı oluş penceresi ve sabit bilgi kesitinde gelecekteki olayları kullanma.

## Uygulama sırası

Her aşama tek başına çalışır bir sürüm bırakır. Aşağıdaki önerilerde Codex zor uygulama işlerini, Gemini küçük işleri üstlenir. Claude yalnız ikisi de aynı işi başaramazsa devreye girer.

### M0 — Kaynak kararları ve pencere
- Bağımlılık yok. AFAD arşivi ve EMSC koşulları hakkındaki M0 soruları [kaynak incelemesiyle](docs/kaynaklar.md) sonuçlandı. M0–M5 yalnız USGS kullanır.
- Codex tek paketli pencereyi hazırlar ve sürümleri kilitler. Kabul için pencere yeniden boyutlandırıldığında üç sentetik nokta görünür kalmalı.

### M1 — Gerçek depremlerle 3B sahne
- M0’a bağlı. Codex USGS GeoJSON alımını, gerçek derinlikli noktaları ve yörünge kamerasını ekler.
- Kabul için 06.02.2023 UTC Türkiye kutusunu indir, sahneyi döndür ve en az iki kimliğin konum ve derinliğini ham yanıtla karşılaştır.

### M2 — Kesintiye dayanıklı katalog
- M1’e bağlı. Codex DuckDB kuyruğunu, yıllık bölmeyi, yeniden denemeyi ve çevrimdışı açılışı ekler.
- Kabul için 19.000 üstü sayımı, 20.000 sonuç sınırını, 429 ve tekrarlayan 503’ü benzet. İşlem sırasında kesip sürdür. Kesintisiz koşuyla aynı kimlikler ve revizyonlar diskte bulunmalı, ağsız sahne açılmalı.

### M3 — Revizyonlar ve Parquet aktarımı
- M2’ye bağlı. Codex 24 saat örtüşmeli USGS güncellemesini ve bilgi kesitini ekler. Gemini Parquet aktarımını sınar.
- Kabul için A→B→A geçmişini üç kesitte göster. Tekrar indirme satır eklememeli. Parquet kopyası geri okunmalı.

### M4 — Zaman çizelgesi ve tamlık
- M3’e bağlı. Codex seçim, oynatma ve Mc hesabını ekler, seçilen depremde derinliğin sabit atanmış olabileceğini belirtir (USGS bunu bildirmediğinden soluk çizim yapılmaz). Mc hücrelere bölünmeden, bütün kutu ve başlangıçtan imlece kadar olan süre için hesaplanır. Gemini kıyı katmanının atfını denetler.
- Kabul için aynı bilgi kesitinde geri sarınca aynı olaylar ve Mc dönmeli. 29, 30, 49 ve 50 olay sınırlarını, eksik derinliği ve sentetik Mc hata hedefini sına.

### M5 — Dinamik kümeler ve b-değeri
- M4’e bağlı. Codex Aki–Utsu, ZBZ ve GK’yı analiz işçisine bağlar. Gemini doğrulama raporunu denetler.
- Analiz işçisinde 150–250 ms beklemeyle (debounce) ardışık istekleri birleştir ve eski işleri iptal et. 500 ms p95 hedefi yalnız filtre ve histogram içindir. 250 bin olay için her karede tam ZBZ hesabı yapılmaz.
- Mc ve b kilitliyken önceden hesaplanan ηⱼ değerlerini ve ebeveynleri önbellekte tut. Sabit başlangıçtan imlece kadar O(N) önek filtresi uygula. η₀ seçimini yalnız bu önekten yap. Bilgi kesiti, başlangıç, filtreler, Mc veya b değişirse önbelleği geçersiz kıl.
- Kabul için oynatırken ve geri sararken kümeler, b±σb ve N aynı imleçte bağımsız toplu hesapla uyuşmalı. Eski sonuç yeni zamana aitmiş gibi görünmemeli. Aşağıdaki doğrulama ve mimarideki dört performans hedefi geçmeli.

## Sonraki işler

- **AFAD ikinci kaynak:** Kayıtlar kaynağıyla ayrı saklanır. İki kaynaktaki aynı deprem eşleştirilir ve sahnede ve analizde bir kez sayılır. Uç nokta yalnız son yaklaşık 1.000 olayı döndürdüğünden geçmiş arşiv buradan alınamaz.
- **v1 sonrası:** Derinlik kesiti ve fay çizgileri.

## Doğrulama

- Sabit tohumlu, etiketli ETAS + Poisson karışımında b=1,0, ΔM=0,1 ve dönemsel Mc=4,5 ile 2,5 kullan. Her dönemde Mc mutlak hatası ≤0,2, eşik sonrası N≥500 iken b mutlak hatası ≤2σb ve ZBZ kümelenmiş olay F1≥0,85 olmalı. GK F1 değerini ayrıca raporla.
- N=49/50, 99/100, 499/500 geçişlerini Mc filtresinden sonra sına. Küçük örnekte ZBZ komşularını tüm çiftleri tarayan referansla karşılaştır.
- Sabit USGS kesitlerinde Kahramanmaraş 2023’te iki büyük şokun ayrımını, İzmit–Düzce 1999’da olay sırasını ve bölgesel b değişimini incele. Her dizi için kimlikleri, pencereyi, türü, Mc, N, belirsizliği ve ZBZ/GK farklarını kaydet.
- Kabul için iki dizinin sonuçları tekrar üretilebilmeli ve literatürden sapmalar açıklanmalı. Örneklem yetersizse maskeyi doğrula. Farklı katalogların sayılarını veya b değerlerini zorla eşitleme.

## Beş risk ve önlem

1. 503 ve kesinti veri boşluğu bırakabilir. Dilimleri küçült, tamamlananları atomik kaydet.
2. USGS kesintisi güncellemeleri durdurabilir. Son başarılı yerel kesiti tarihiyle göster.
3. Eski bir revizyon analizi bozabilir. Bilgi kesiti değişince önbelleği yenile.
4. Değişen tamlık ve ölçekler b’yi çarpıtabilir. Türleri ayır, Mc ve N maskesini uygula.
5. Yoğun kümeler oynatmayı yavaşlatabilir. Eski işleri iptal et, kare sürelerini ve sonuç gecikmesini ayrı ölç.

## Bilinen sınırlar

- ZBZ, ETAS testinin ikinci döneminde F1≥0,85 hedefini tutturmuyor (0,75) ve bu veride hiçbir eşik tutturamıyor ([ölçümler](docs/dogrulama.md)). 27 Aralık 2026 kararı: hedef düşürülmedi, sınır olarak kabul edildi.

## Açık sorular

- AFAD hangi aşamada eklenecek, kullanım izni nasıl netleşecek? Eşleştirmede zaman, uzaklık ve büyüklük toleransları ne olacak, çakışmada hangi kaynağın değeri gösterilecek?
- İzmit–Düzce’de bölgesel b değişimi USGS verisiyle görülemiyor, Mc üstünde yeterli deprem kalmıyor ([ölçümler](docs/dogrulama.md)). AFAD verisi eklenince yeniden bakılacak mı?
