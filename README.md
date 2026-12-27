# Hiposantr

Türkiye ve çevresinin deprem geçmişini gerçek derinliğiyle 3B gösteren Windows masaüstü uygulaması. Rust ile yazıldı, sunucusu yok, katalog bir kez indikten sonra internetsiz de açılıyor.

*Hiposantr (iç merkez), depremin yer altında başladığı noktadır.*

> Hiposantr geçmiş kayıtları inceleme aracıdır, deprem tahmini yapmaz.

![Hiposantr'da 1900'den bugüne 36.446 deprem: solda 3B sahne, sağda tamlık büyüklüğü paneli, altta zaman çizelgesi](docs/ekran.png)

## Özellikler

- **Gerçek derinlik:** Depremler yer altındaki konumlarında çizilir, üç eksende de ölçek aynıdır. Renk derinliği, boyut büyüklüğü gösterir.
- **1900'den başlayan katalog:** 35–43°K, 25–46°D kutusundaki kayıtlar USGS'ten iner ve bilgisayarda DuckDB dosyasında saklanır.
- **Kesintiye dayanıklı indirme:** Uygulama yarıda kapanırsa indirme kaldığı yerden sürer. İstediğiniz zaman duraklatabilirsiniz.
- **Güncelleme ve kayıt geçmişi:** Her açılışta ve "Yenile" düğmesiyle yeni ve değişen kayıtlar alınır. Değişen kaydın eski hali silinmez, "Bilgi kesiti" menüsünden kataloğun önceki halleri görülebilir.
- **Zaman çizelgesi:** Seçilen tarih aralığı ileri oynatılır veya imleçle geri sarılır. M6,5 ve üzeri depremler çubukta işaretlidir.
- **Deprem seçimi:** Tıklanan depremin ayrıntıları ve kayıt geçmişi görünür.
- **Tamlık büyüklüğü (Mc):** Kataloğun hangi büyüklükten itibaren eksiksiz sayılabileceği, seçilen büyüklük türü ve imlece kadar olan süre için hesaplanır. Veri azsa "yetersiz veri" yazar.
- **b-değeri ve kümeler:** b-değeri hata payıyla verilir. Depremler Zaliapin–Ben-Zion yöntemiyle kümelenmiş ve arka plan olarak ayrılır, Gardner–Knopoff ile karşılaştırılır. Yöntemlerin ne kadar tuttuğu [doğrulama raporunda](docs/dogrulama.md).
- **Parquet aktarımı:** Seçili bilgi kesiti, başka araçlarda açılabilen Parquet dosyalarına yazılır.
- **Eksik veri gizlenmez:** Derinliği bilinmeyen depremler sahneye konmaz, sayıları ayrıca yazılır. İnemeyen dilimler hata olarak görünür.

## Kurulum

1. [Son sürümden](https://github.com/ardagonca/hiposantr/releases/latest) `hiposantr-…-windows-x64.zip` dosyasını indirin.
2. Zip'i bir klasöre çıkarıp `hiposantr.exe` dosyasını açın. Kurulum gerekmez.

Dosya imzalı değildir, bu yüzden Windows SmartScreen uyarı gösterebilir. "Ek bilgi" ve "Yine de çalıştır" ile açılır.

İlk açılışta indirme kendiliğinden başlar. Katalog `%LOCALAPPDATA%\Hiposantr\catalog.duckdb` dosyasına yazılır, Parquet aktarımları da aynı klasöre `katalog-…` adıyla kaydedilir. Uygulamayı kaldırmak için `hiposantr.exe` dosyasını ve bu klasörü silmek yeterlidir.

### Kaynaktan derleme

Gerekenler:

- Windows 11
- Güncel kararlı [Rust](https://rustup.rs/)
- Visual Studio Build Tools, "Desktop development with C++" bileşeniyle

```sh
git clone https://github.com/ardagonca/hiposantr.git
cd hiposantr
cargo run --release
```

DuckDB de kaynaktan derlendiği için ilk derleme uzun sürer, 10 dakikayı geçebilir.

## Kontroller

| İşlem | Fare | Klavye |
|---|---|---|
| Döndür | Sol tuşla sürükle | |
| Kaydır | Sağ veya orta tuşla sürükle | `W` `A` `S` `D` veya oklar |
| Yakınlaştır | Tekerlek | `+` / `-` |
| Üstten / yandan bakış | | `T` / `Y` |
| Görünümü sıfırla | | `R` |
| Deprem seç / seçimi temizle | Tıkla / boşluğa tıkla | – / `Esc` |
| Oynat / durdur | "Oynat" düğmesi | Boşluk |

## Nasıl çalışıyor

```mermaid
flowchart LR
    USGS[USGS FDSN] -->|GeoJSON| AG[Ağ işçisi]
    AG --> KAT[Katalog işçisi]
    KAT <--> DB[(DuckDB)]
    KAT --> UI[Arayüz: egui]
    UI --> SAHNE[3B sahne: wgpu]
```

Ağ ve veritabanı işleri ayrı iş parçacıklarında yürür, arayüz bunları beklemez. İndirme yıllık dilimlere bölünür, USGS'in 20.000 kayıtlık sorgu sınırına yaklaşan dilimler ikiye ayrılır. Her dilimin kayıtları ve "tamamlandı" işareti aynı transaction'da yazılır, bu yüzden yarım kalmış bir dilim tamamlanmış görünmez.

| Dosya | Görevi |
|---|---|
| [`src/main.rs`](src/main.rs) | Pencere, durum bilgisi ve lejant |
| [`src/catalog.rs`](src/catalog.rs) | İndirme akışı, dilim bölme, yeniden deneme |
| [`src/ingest.rs`](src/ingest.rs) | GeoJSON ayrıştırma ve doğrulama |
| [`src/store.rs`](src/store.rs) | DuckDB tabloları ve transaction'lar |
| [`src/scene.rs`](src/scene.rs) | Koordinat dönüşümü, kamera, deprem seçimi, GPU çizimi |
| [`src/timeline.rs`](src/timeline.rs) | Zaman aralığı ve oynatma |
| [`src/mine.rs`](src/mine.rs) | Mc, b-değeri ve kümeleme |
| [`src/analysis.rs`](src/analysis.rs) | Analiz işçisi, iptal ve bekleme |

## Yol haritası

- [x] **M0:** Pencere ve veri kaynağı kararları
- [x] **M1:** Gerçek depremlerle 3B sahne
- [x] **M2:** Kesintiye dayanıklı yerel katalog
- [x] **M3:** Katalog güncelleme, kayıt geçmişi ve Parquet aktarımı
- [x] **M4:** Zaman çizelgesi, deprem seçimi, kıyı çizgileri ve tamlık büyüklüğü (Mc)
- [x] **M5:** b-değeri ve deprem kümeleri ([bilinen sınırlar ve ölçülmeyenler](docs/dogrulama.md))

## Geliştirme

```sh
cargo fmt --check
cargo clippy --all-targets
cargo test
```

Testler ağa çıkmaz, `tests/fixtures` altındaki kayıtlı USGS yanıtlarını ve sahte bir kaynağı kullanır.

Ayrıntılı belgeler: [uygulama planı](PLAN.md), [mimari](docs/mimari.md), [analiz yöntemleri](docs/madencilik.md), [arayüz tasarımı](docs/arayuz.md), [veri kaynakları](docs/kaynaklar.md). Bu belgeler henüz yazılmamış özellikleri de anlatır.

## Veri kaynağı

Deprem verileri [USGS FDSN Event Web Service](https://earthquake.usgs.gov/fdsnws/event/1/) üzerinden alınır. Kıyı çizgileri [Natural Earth](https://www.naturalearthdata.com/) verisidir (kamu malı, [ayrıntılar](assets/README.md)). Küçük depremlerin kaydı döneme göre değişir, eski yıllarda az deprem görünmesi az deprem olduğu anlamına gelmez.

## Lisans

Hiposantr'ın kodu [MIT lisanslıdır](LICENSE). Üçüncü taraf bileşenlerin lisansları yayın paketindeki `UCUNCU-TARAF-LISANSLARI.txt` dosyasındadır, bu paketi `python tools/paket.py` üretir.
