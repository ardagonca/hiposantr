# Deprem Dedektifi — v1 arayüz tasarımı (egui + wgpu)

Windows 11 yerli masaüstü uygulaması için tek pencereli, koyu temalı 3B deprem inceleme ekranı. Kapsam yalnız [PLAN.md](../PLAN.md) ve [mimari.md](mimari.md) v1 sınırları içindedir.

## 1. Yerleşim ve ASCII taslak

```text
+--------------------------------------------------------------------------------------------------+
| Deprem Dedektifi | [USGS v] [Kesit K: Son v] [Yenile] [Parquet] | [Çevrimdışı / İndirme %] | [?] |
| Gözlem ve geçmiş katalog inceleme aracıdır; deprem tahmini yapmaz.                               |
+-------------------------------------------------------------------+------------------------------+
|                                                                   | FİLTRE VE KATMAN             |
|                     3B YERALTI SAHNESİ (wgpu)                     | Büyüklük türü: [Mw v]        |
|        Saydam yüzey çizgi ağı + kıyılar + aktif faylar            | Derinlik: [  0 ]-[700] km    |
|            Gerçek derinlikte olay noktaları (ECEF)                | Renk: (o) Derinlik ( ) Zaman |
|                                                                   | Katman: [x] Kıyı [x] Fay     |
|   [Renk ölçeği]   [Boyut: M3 M5 M7]   [Derinlik eksik: N]        +------------------------------+
|                                                                   | SEÇİLİ OLAY / REVİZYON       |
|   [Seçili nokta halkası + koordinat/derinlik etiketi]             | Kimlik, M, tür, km, USGS     |
|                                                                   | Geçmiş: A -> B -> A          |
|                                                                   +------------------------------+
|                                                                   | ANALİZ (Mc / b / ZBZ / GK)   |
|                                                                   | Mc | b±σb (N sınıfı) | Küme  |
+-------------------------------------------------------------------+------------------------------+
| [|> Oynat] [Hız: 7g/sn v] | [1900]=====|====^===|========[2026] | Aralık: Baş–Bitiş | M≥6,5 |    |
|                           |        ^ büyük deprem işaretleri    | Durum: Hazır / Hesaplanıyor    |
+--------------------------------------------------------------------------------------------------+
```

Üst çubuk sabit (28+20 px), sağ denetim paneli daraltılabilir (320–360 px), alt zaman çizelgesi sabit (64 px), orta alan tüm kalan boşluğu wgpu 3B sahnesine ayırır.

## 2. Fare ve klavye denetimleri

| Alan | Fare | Klavye |
|---|---|---|
| Kamera | Sol sürükle: odak çevresinde döndür; Sağ/Orta sürükle: kaydır; Tekerlek: yakınlaştır | `W/A/S/D` veya oklar: kaydır; `+/-`: yakınlaştır; `R`: Türkiye odağına sıfırla; `T`: üstten, `Y`: yandan kesit |
| Derinlik kesiti | Sağ panelde çift uçlu aralık sürgüsü (km) | `[` / `]`: alt derinlik sınırı ±10 km; `Shift+[` / `]`: üst sınır ±10 km; `0`: tam derinlik |
| Seçim | Sol tık: R32Uint kimlik tamponundan tek olay seç; boşluğa tık: temizle | `Esc`: seçimi temizle; `Tab`: seçili olayın revizyon satırları arasında geç |
| Zaman çizelgesi | İmleci sürükle; aralık uçlarını sürükle; büyük deprem işaretine tıkla | `Space`: oynat/duraklat; `Sol/Sağ`: 1 gün, `Shift+Sol/Sağ`: 30 gün; `1–4`: hız; `Home/End`: aralık uçları |

## 3. Görsel dil ve erişilebilirlik

- **Koyu tema (WCAG AA ≥4,5:1 metin, ≥3:1 arayüz):** Sahne arka planı `#0B0F14`, ana panel `#141A22`, kart `#1B232E`, kenarlık `#2B3646`, birincil metin `#E8EEF5`, ikincil metin `#9AA8B8`, yüzey çizgi ağı `#263242` (%45 saydam), kıyı `#6B7D93`, aktif fay `#E69F00`.
- **Renk kodlaması (renk körü güvenli):** Kullanıcı tek anahtarla **Derinlik** veya **Zaman** seçer. Sürekli ölçek için algısal olarak tekdüze **Cividis** kullanılır: sığ/yeni `#FDE725` → orta `#7C7B78` → derin/eski `#00224E` (alternatif yüksek ayrım: Viridis `#FDE725` → `#21918C` → `#440154`).
- **Kategorik vurgular (Okabe–Ito):** Seçili olay halkası `#F0E442`, ZBZ kümelenmiş `#56B4E9`, ZBZ arka plan `#999999`, GK artçı farkı `#CC79A7`, uyarı `#E69F00`, hata `#D55E00`.
- **Boyut:** Yalnız büyüklüğe (M) bağlı simgesel çap; küçük olaylar 3 px, büyükler 16 px ile sınırlanır (üstel görsel sıkıştırma). Sahne köşesinde M3/M5/M7 lejantı ve “işaretçi boyu simgeseldir” notu yer alır. Derinliği eksik olaylar 3B dışında tutulur, köşede sayacı gösterilir; negatif derinlik yüzeye sıkıştırılmaz.

## 4. Zaman çizelgesi

- **Denetimler:** Oynat/duraklat, hız seçici (`1g/sn`, `7g/sn`, `30g/sn`, `1y/sn`), başlangıç–bitiş aralık kulpları ve serbest sürüklenen imleç. Oynatma seçili bilgi kesitini (K) sabit tutar, yalnız oluş zamanını ilerletir.
- **Büyük deprem işaretleri:** Çubuk üstünde eşik üstü olaylar (varsayılan `M≥6,5`, üstte `M≥7,5` uzun çentik) `#F0E442` dikey işaret olarak görünür; üzerine gelince tarih/M/konum ipucu açılır, tıklayınca imleç o ana atlar.
- **Akıcılık:** Sürüklerken 3B filtre GPU’da anlık güncellenir; analiz işçisi 150–250 ms beklemeyle (debounce) tetiklenir, eski iş iptal edilir.

## 5. Analiz panelleri (Mc, b-değeri ve kümeler)

Tüm paneller yalnız seçili bilinen büyüklük türü (`Mw`, `Mww`, `ML`, `mb`, `Ms`) için çalışır; bilinmeyen türler dışlanır ve dışlanan sayı gösterilir. Hesaplama sürerken veya kesit/imleç değiştiğinde eski sonuç gizlenir (eski çıktı yeni zamana aitmiş gibi gösterilmez).
- **Mc paneli:** Ham `N`, kullanılan yöntem (`MAXC+0,2` [N=30–49] veya `MBS ΔM_co=0,5` [N≥50]), `Mc` değeri ve küçük büyüklük histogramı. Ham `N<30` ise **`yetersiz veri`** etiketi gösterilir ve Mc boş kalır. MBS kararlılık sağlamazsa `belirsiz` rozeti ve gerekçesi yazılır.
- **b-değeri paneli:** `M≥Mc` sonrası `N`, `b ± σb` (Aki–Utsu / Shi–Bolt) ve güven sınıfı rozeti: `N<50` → **`yetersiz veri (maskeli)`**, `50–99` → `kaba tarama`, `100–499` → `standart`, `≥500` → `yüksek kesinlik`.
- **Kümeler paneli (ZBZ & GK):** ZBZ (`q=0,5`, `d_f=1,6`) için `log₁₀η` mini dağılımı, seçilen `η₀` çukuru, kümelenmiş/arka plan sayıları ve aynı `M≥Mc` örnekleminde bağımsız GK karşılaştırma tablosu. `b` maskeliyse veya `η₀` çukuru seçilemiyorsa ZBZ **`yetersiz veri / çukur belirsiz`** durumuna geçer, küme katmanı çizilmez.

## 6. Uygulama durumları

- **İlk indirme:** Üst şeritte ilerleme çubuğu (tamamlanan/toplam dilim, kaydedilen olay sayısı, kalan/etkin istek), `Duraklat` / `Sürdür` düğmesi. Gelen dilimler tamamlandıkça 3B sahne kademeli dolar.
- **Çevrimdışı:** Üstte `#E69F00` `Çevrimdışı` rozeti ve `Son yerel kesit: YYYY-AA-GG SS:DD UTC` etiketi; tüm yerel analiz, oynatma ve Parquet aktarımı kesintisiz çalışır, `Yenile` ağ uyarısı verir.
- **Hata:** 429/503 geri çekilme sayacı veya başarısız dilim sayısı `#D55E00` şeritte listelenir; eksik dilim asla tamamlandı sayılmaz. `Başarısız dilimleri yeniden dene` düğmesi ve kısa hata ayrıntısı bulunur.
- **Boş sonuç:** Seçili filtre, derinlik kesiti veya zaman aralığında 0 olay varsa sahne üstünde engelleyici olmayan “Bu filtrelerle eşleşen deprem yok” kartı, `Filtreleri sıfırla` düğmesi ve varsa derinliği eksik olay sayısı görünür.

## 7. Tahmin yapmama bildirimi

Üst çubuğun hemen altında her ekranda görünür, kapatılamayan sabit şerit yer alır: **“Gözlem ve geçmiş katalog inceleme aracıdır; deprem tahmini yapmaz.”** Aynı ifade analiz paneli altbilgisinde ve dışa aktarılan rapor/özetlerde de korunur.

## 8. Aşama eşlemesi (M1–M5)

| Aşama | Arayüz bileşenleri |
|---|---|
| **M1** | 3B wgpu sahnesi, USGS GeoJSON gerçek derinlikli noktalar, fare/klavye yörünge-kaydırma-yakınlaştırma kamerası, temel renk/boyut lejantı ve sabit tahmin yapmama şeridi. |
| **M2** | İlk indirme ilerleme çubuğu, `Duraklat`/`Sürdür`, 429/503 ve eksik dilim hata şeridi, çevrimdışı rozeti ve son yerel kesit tarihi. |
| **M3** | 24 saat örtüşmeli `Yenile` düğmesi, bilgi kesiti (`Kesit K`) seçici, seçili olayda revizyon geçmişi (`A→B→A`), `Parquet` dışa aktarım düğmesi. |
| **M4** | Alt zaman çizelgesi (oynat/duraklat, hız, aralık, büyük deprem işaretleri), derinlik kesiti sürgüsü, R32Uint olay seçimi ve ayrıntı kartı, kıyı/fay anahtarları ve lisans atıfları (Natural Earth, GEM CC BY-SA 4.0), büyüklük türü seçici, boş sonuç kartı ve **Mc** paneli. |
| **M5** | **b-değeri** (`b±σb`, N sınıfları/maske) ve **ZBZ / GK** küme panelleri, sahne küme renklendirmesi, debounce/iptal hesaplama göstergesi ve eski analiz gizleme. |

## v1 kapsamı dışında bırakılanlar

AFAD ve EMSC kaynak seçicileri; sürü tespiti, fay boyunca göç ve FDR hız sapması panelleri; erken uyarı veya tahmin göstergeleri; canlı dalga biçimi (sismogram) görünümü; otomatik büyüklük ölçeği dönüşümü; arazi (DEM), uydu/sokak harita karoları ve 3B fay düzlemi çizimi; çoklu pencere/bulut eşitleme; Linux/macOS uyarlamaları; iki tarama arasında gözlenmemiş ara revizyonların üretilmesi.
