# Hiposantr — Windows 11 için yerel mimari

Tek geliştirici, tek Rust süreci, yerel disk ve ücretsiz veri kaynakları. Ağ yalnızca katalog indirmek için gerekir. Uygulama gözlemleri inceler, deprem tahmini yapmaz.

## En küçük proje

- Tek Cargo paketi ve tek çalıştırılabilir crate yeterli. Ayrı workspace ve kütüphane paketleri ortak tüketici çıkana kadar bakım yükü getirir.
- `main` işçileri bağlar, `ui` etkileşimi, `scene` GPU kaynaklarını, `ingest` USGS alımını, `store` işlemleri, `mine` analizleri yönetir. Modül sınırları birim testlerine yeter.
- eframe’in wgpu arka ucunu ve onunla uyumlu egui-wgpu sürümünü seç. Rust crate sürümleri ve Windows derleme uyumu doğrulanmadı. M0’da çalışan kümeyi Cargo.lock ile sabitle.

## Katalog alımı

- v1’in tek deprem kataloğu USGS’dir. AFAD uç noktası testlerde yalnızca son yaklaşık 1.000 olayı (4,5 gün) döndürdü ve açık lisans metni bulunamadı. EMSC veri setleri atıfla CC BY 4.0 kapsamındadır. Veritabanının toplu kopyalanması önceden yazılı izin gerektirdiğinden EMSC ancak sonraki sürümlerde değerlendirilebilir. Her ikisi de v1 kapsamı dışındadır.
- Katalog kaynağı kamu malı [USGS FDSN Event](https://earthquake.usgs.gov/fdsnws/event/1/). GeoJSON ve `eventtype=earthquake` seçimi olay kimliğini korur, patlamaları dışarıda bırakır.
- İlk turda 1900-01-01 UTC ile tur başlangıcı T arasını yıllara ayır. Sabit T, indirme boyunca hedefin değişmesini önler. Tarihsel kapsama ve küçük olayların kaydı dönemlere göre değişir.
- Aynı filtrelerle önce `count` çağır. 19.000 üzerindeki aralığı ortadan ikiye böl. 20.000 sınırına kalan pay, sayım sırasında eklenen olayları karşılar.
- UTC milisaniye cinsinden kapalı aralıkları [a,m] ve [m+1,b] biçiminde böl. Böylece uçlar bir kez işlenir. `query` sonucu 20.000 ise veya sınır aşımı 400 dönerse yeniden böl.
- Tek milisaniyede bölme tükenirse dilimi hatalı bırak ve göster. Eksik veriyi tamamlandı sayma. Diğer 400 yanıtlarını sorgu hatası olarak bildir.
- Dilimleri kalıcı kuyruğa yaz. Üst dilimi çocuklarıyla tek işlemde değiştir. Yanıtı bütünüyle doğrula, revizyonları ve tamamlandı işaretini aynı DuckDB işleminde kaydet. Boş yanıt da tamamlanır.
- Açılışta yarım kalan işleri beklemeye al ve aynı turu sürdür. Tekilleştirme yeniden indirmeyi güvenli kılar. Bozuk yanıtın hata metnini sakla, ilerleme imlecini geçirme.
- Kaynak başına tek istek ve 30 sn zaman aşımı kullan. Ağ hatası, 429 ve 5xx için rastgele sapmayla 1, 2, 4, 8, 16 sn bekle, daha uzun Retry-After değerine uy. Büyük dünya sorgularında ölçülen 503 tekrarlanırsa yıllık veya daha kısa dilimi ikiye böl ve kalan deneme bütçesini çocuklara devret. Bütçe biterse işi elle sürdürmek üzere duraklat.
- Her açılışta ve elle yenilemede 1900’den yeni T’ye kadar `updatedafter=önceki başarılı T − 24 saat` filtresiyle aynı bölme yöntemini çalıştır. Eski depremlerin geç düzeltmeleri de gelir.
- T’yi yalnızca tüm yapraklar tamamlanınca ilerlet. Örtüşme gecikmelere karşı pay sağlar. Aylık tam tarama kaçan mevcut kayıtları uzlaştırır. Listeden kaybolmak tek başına silinme kanıtı sayılmaz.

## Yerel veri ve geçmiş

Tek doğruluk kaynağı kullanıcı profilindeki DuckDB dosyasıdır. Analitik sorgu ve işlem günlüğü aynı yerde kalır. Parquet yalnızca istek üzerine oluşturulan taşınabilir anlık kopyadır.

| Tablo | Alanlar ve gerekçe |
|---|---|
| run | tur kimliği, kaynak, T, önceki imleç, filtreler, durum. Yarım tur aynı kapsamla sürer. |
| slice | tur, başlangıç ve bitiş birleşik anahtar, durum, deneme, hata, satır sayısı. İlerleme tekrar kurulabilir. |
| revision | sıra kimliği, kaynak, dış kimlik, oluş zamanı, kaynak güncelleme zamanı, yerel kayıt zamanı, enlem, boylam, derinlik_km, büyüklük, tür, durum, ham kayıt. Önceki çözüm korunur. |
| layer | katman, sürüm, kaynak adresi, lisans, indirme tarihi. Harita yeniden üretilebilir. |

- Zamanları UTC milisaniye, koordinat ve ölçüleri f64 sakla. Bilinmeyen değer NULL kalır. Kaynak güncelleme zamanı yoksa bunu açıkça işaretle.
- Kaynak ve dış kimlik başına son gözlemle güncelleme zamanı ve normalleştirilmiş içeriği karşılaştır. Aynıysa atla, farklıysa ekle. A→B→A değişimi böylece korunur.
- “K tarihinde bildiklerimiz” için yerel kayıt zamanı ≤ K satırlarından her kaynak kimliğinin en son kaynak sürümünü al. Kaynak zamanı yoksa yerel zamanı, eşitlikte sıra kimliğini kullan.
- İlk indirmeden önceki bilgi geçmişi bilinmez. İki tarama arasında kaçan ara sürümler üretilemez. Oynatma, seçili bilgi kesitini sabit tutup oluş zamanını ilerletir.
- Parquet dışa aktarımında aynı okuma işlemiyle revizyonları ve kesit bilgisini geçici dizine yaz. Tamamlanınca adlandır, böylece yarım kopya açılmaz.

## USGS kataloğunun analizi

- Mw, Mww, ML, mb, Ms ve bilinmeyen türleri ayrı tut. Tür dönüşümü yapma. Farklı ölçeklerin dağılımları doğrudan karşılaştırılamaz.
- DuckDB’den sabit bilgi kesiti K ve imleçte biten oluş penceresini al. UTC milisaniye damgalarının farkını ZBZ için yıla, GK için güne çevir. Zaman sıralı dizide ikili arama ve bölgesel rstar indeksi kullan.
- Tek bölge, dönem ve bilinen büyüklük türü için ΔM=0,1 kullan. Ham N<30 ise Mc yok, 30–49 için MAXC+0,2, N≥50 için ΔM_co=0,5 aralıklı MBS (iki uç dahil altı nokta) kullan. Kararlılık sağlanmazsa sonucu belirsiz göster.
- M≥Mc sonrasında N<50 ise b maskeli, 50–99 yalnız kaba tarama, N≥100 standart harita, N≥500 yüksek kesinlik sınıfıdır. Aki–Utsu b ile Shi–Bolt σb ve N birlikte gösterilir.
- Zaliapin–Ben-Zion (ZBZ) için yıl cinsinden zaman farkı, km cinsinden 2B episantr uzaklığı, q=0,5, d_f=1,6 ve aynı örneklemden hesaplanan b kullan. η₀ için log₁₀η dağılımındaki iki tepe arasındaki çukuru seç. b veya çukur belirlenemiyorsa ZBZ sonucu verme. Gardner–Knopoff (GK) aynı M≥Mc örnekleminde bağımsız karşılaştırmadır.
- Formüller için [madencilik](madencilik.md) §§1, 2, 4 ve 8 geçerlidir. Mc öncesi ve sonrası sayıları ayır. Bilinmeyen türleri analizden çıkar. Arayüz ve çıktılarda tahmin iddiası kullanma.

## Yeraltı sahnesi

- [egui-wgpu CallbackTrait](https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html) ile hazırlıkta renk, derinlik ve kimlik hedeflerine çiz, boyamada rengi egui paneline aktar. Böylece sahnenin derinlik tamponu bağımsız kalır.
- WGS84 elipsoidi üzerinde yükseklik olarak bildirilen derinliğin negatifini kullan. Dünya merkezli koordinatlara dönüştür, üç eksende aynı metre ölçeğini koru. Kaynakların düşey referans uyumu doğrulanmadı, arazi düzeltmesi varsayma.
- Derinliği eksik olayları 3B dışında say, negatif derinliği yüzeye sıkıştırma. İşaretçi boyu simgeseldir. Seçimde bildirilen km ve kaynak görünür.
- CPU’da merkez ve konumları f64 hesapla. Her bölgesel grubun merkezine göre f32 ofsetleri yükle. Kamera ile grup merkezi farkını f64 çıkarıp f32’ye indir. Yakın planda büyük koordinatlardan doğan titreme azalır.
- Tek dörtgeni örnekleyerek dairesel noktalar çiz. Örnek başına konum, derinlik, zaman ve seçim dizini taşı. Zamanı tam sayı gün ve gün içi milisaniye olarak ayır, 1900’den beri geçen süre hassasiyet kaybetmez.
- Odak çevresinde döndürme, kaydırma ve tekerlekle yakınlaştırma kullan. Yüzeyi saydam çizgi ağı olarak çiz. Böylece yandan bakışta yeraltı görünür kalır.
- Derinlik aralığı ve oynatma penceresini GPU’da aynı filtreyle uygula. Oynat, duraklat, hız ve sürükleme zaman sınırlarını değiştirirken analiz işçisine yeni pencereyi iletir. Eski analiz katmanını gizle, yalnız eşleşen kesit ve imlecin kümelerini, Mc ve b değerlerini birlikte göster. Her karede veri yüklemek gerekmez.
- Tıklamada görünür olayları CPU’da aynı kamera dönüşümüyle ekrana izdüşür, imlecin altındaki en öndeki olayı seç. Yalnız tıklamada çalıştığı için GPU kimlik hedefi ve asenkron okuma gerekmez.
- [Natural Earth kıyıları](https://www.naturalearthdata.com/about/terms-of-use/) kamu malıdır. [GEM aktif faylarını](https://github.com/GEMScienceTools/gem-global-active-faults) ayrı CC BY-SA 4.0 katmanı olarak atıf ve değişiklik kaydıyla sakla. İkisini de çevrimdışı yüzey çizgileri olarak kullan, fay düzlemi çıkarma.

## İş parçacıkları ve ölçüm

- Ağ işçisi indirir ve ayrıştırır. Tek yazıcı işçisi DuckDB işlemlerini yürütür. Analiz işçisi ayrı okuma bağlantısıyla tutarlı kesit alır. Böylece ağ ve uzun sorgu arayüzü bekletmez.
- Mc, b±σb ve N doğrusal sürede hesaplandığından her karede arayüzde hesaplanır ve hep ekrandaki imlece aittir. Mc hata payı ile ZBZ ve GK analiz işçisinde çalışır.
- Analiz işçisinde 150–250 ms beklemeyle (debounce) ardışık istekleri birleştir ve eski işleri iptal et. 500 ms p95 hedefi yalnız filtre ve histogram içindir. 250 bin olay için her karede tam ZBZ hesabı yapılmaz.
- Mc ve b kilitliyken önceden hesaplanan ηⱼ değerlerini ve ebeveynleri önbellekte tut. Sabit başlangıçtan imlece kadar O(N) önek filtresi uygula. η₀ seçimini yalnız bu önekten yap. Bilgi kesiti, başlangıç, filtreler, Mc veya b değişirse önbelleği geçersiz kıl.
- İşçiler arasında iki dilimlik sınırlı kanal bellek artışını önler. Arayüz son filtre isteğini beklemeden değiştirir, yalnız güncel istek numaralı değişmez sonuçları alır. Hazır olduğunda işçi yeniden çizim ister.
- Arayüz disk, ağ, sorgu, işçi bitişi veya GPU okumasını beklemez. Kare başına en çok 4 MiB aktarır, yeni sahne hazır olana kadar eskisini gösterir. Eski sorguların sonuçlarını atar.

Sonuçlar [doğrulama raporunda](dogrulama.md). Ölçüm koşulları: Windows 11, 16 GB RAM, SSD, tümleşik GPU, 1080p ve release derlemesinde CPU/GPU modelini kaydet. Sabit tohumlu 1 milyon olayla üç koşunun en kötü sonucunu raporla.

| Hedef | Ölçüm ve gerekçe |
|---|---|
| 250 bin görünür noktayla p95 kare ≤ 33 ms | 10 sn ısınma sonrası aktarım ve analiz sürerken 60 sn kamera turunda kare aralıklarını kaydet. Akıcı oynatmayı sınar. |
| Seçim p95 ≤ 100 ms | 100 tıklamadan ayrıntının çizimine kadar süreyi ölç. GPU geri okumasını kapsar. |
| Filtre ve histogram p95 ≤ 500 ms | 50 farklı filtrede istekten sonucun gösterimine kadar ölç. Etkileşim gecikmesini yakalar. |
| ≥ 5.000 olay/sn ve tepe özel bellek ≤ 2 GiB | Yerel GeoJSON tekrarında ilk ayrıştırmadan son işleme kadar say, Windows Performans İzleyicisi ile belleği izle. Ağ değişkenliğini ayırır. |

## Parça testleri

- Alım için sahte HTTP yanıtlarıyla 19.001, 20.000, sınır hatası, boş aralık, uç milisaniyeler, 429, tekrarlayan 503 ve geç düzeltmeyi sına.
- Depolamada işlem öncesi ve sonrası süreci kes. Yeniden açınca kesintisiz koşuyla aynı kayıtları, A→B→A geçmişini, K kesitlerini ve Parquet satırlarını karşılaştır.
- Analizde yakın artçıları, tarih çizgisini, değişen konumu ve eksik türleri elle doğrula. Kilitli Mc ve b ile önek sonucunu aynı parametrelerde tam hesapla karşılaştır.
- Sabit tohumlu, etiketli ETAS + Poisson karışımında b=1,0, ΔM=0,1 ve dönemsel Mc=4,5 ile 2,5 kullan. Her dönemde Mc mutlak hatası ≤0,2, eşik sonrası N≥500 iken b mutlak hatası ≤2σb ve ZBZ kümelenmiş olay F1≥0,85 olmalı. GK F1 değerini ayrıca raporla. PLAN’daki iki gerçek diziyi ve ileri/geri oynatmayı bağımsız toplu hesapla denetle.
- Sahnede aynı koordinattaki 0 ve 100 km noktaların uzaklığını, yakın planda 1 m farkı, örtüşen kimlikleri ve kesit uçlarını sınayan sabit kamera testi çalıştır.
- Arayüzde kuyrukları doldur, sorguyu geciktir ve zamanı hızla sürükle. Son filtre kazanmalı, eski seçim dönmemeli ve kare hedefi korunmalı.

## Çalıştırılabilir kilometre taşları

| Aşama | Teslim ve kabul ölçütü |
|---|---|
| M0 — Kaynak kararları ve pencere | M0 kaynak soruları [kaynak incelemesiyle](kaynaklar.md) sonuçlandı. Yeniden boyutlandırılan pencerede üç sentetik nokta görünür. |
| M1 — Gerçek depremlerle 3B sahne | 06.02.2023 Türkiye USGS verisinde iki konum ve derinlik ham kayıtla uyuşur, kamera döner. |
| M2 — Kesintiye dayanıklı katalog | Dilimler kesintiden sonra aynı kayıtlarla tamamlanır, DuckDB çevrimdışı açılır. |
| M3 — Revizyonlar ve Parquet aktarımı | USGS güncellemesi A→B→A geçmişini korur, Parquet kopyası geri okunur. |
| M4 — Zaman çizelgesi ve tamlık | Kıyı, fay, seçim ve derinlik kesiti çalışır. Geri sarınca olaylar ve Mc tekrarlanır, sentetik Mc testi geçer. |
| M5 — Dinamik kümeler ve b-değeri | ZBZ, GK ve b±σb imleçle güncellenir. PLAN doğrulamaları ve dört performans hedefi geçer. |

## En önemli beş risk

1. Katalog değişirken olay kaçabilir. Örtüşmeli yenileme ve tam taramayla farkları kaydet.
2. USGS kesintisi güncellemeleri durdurabilir. Son başarılı yerel kesiti tarihiyle göster.
3. Eski bir revizyon analizi bozabilir. Bilgi kesiti değişince önbelleği yenile.
4. Derinlik referansı ve tarihsel eksiklikler yanıltabilir. Kaynağı, bilinmeyenleri ve kapsama uyarısını görünür tut.
5. Tümleşik GPU yoğun sahnede yavaşlayabilir. Görüş dışı grupları ele ve ölçümlerle görünür nokta bütçesini doğrula. Eski analiz işlerini iptal et.

**v1 dışında** sürü tespiti, fay boyunca göç, FDR hız sapması, deprem tahmini, erken uyarı, canlı dalga biçimleri, otomatik büyüklük dönüşümü, arazi ve 3B fay modelleri, bulut eşitleme, diğer işletim sistemleri ve eksiksiz tarihsel revizyon garantisi kalır.
