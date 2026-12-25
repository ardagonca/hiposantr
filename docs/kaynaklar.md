# Deprem Veri Kaynakları İncelemesi (AFAD & EMSC)

## 1. AFAD (`apiv2/event/filter`)

- **302 Yönlendirmesi ve Sorgu Parametreleri `[test edildi]`:** `https://deprem.afad.gov.tr/apiv2/event/filter?start=...&end=...` isteği HTTP 302 ile `https://servisnet.afad.gov.tr/apigateway/deprem/apiv2/event/filter?start=...&end=...` adresine yönlenir; sorgu parametreleri yönlendirmede korunur.
- **Çalışan ve Boş Dönen URL Karşılaştırması `[test edildi]`:**
  - Çalışan: `.../event/filter?start=2026-12-22%2000:00:00&end=2026-12-23%2000:00:00` → HTTP 200, **188 kayıt**.
  - Boş dönen: `.../event/filter?start=2023-02-06T00:00:00&end=2023-02-06T23:59:59` (ve `%20` formatı) → HTTP 200, **0 kayıt**.
- **Neden 2023-02-06 Sıfır Döndü? (Tarih Testleri) `[test edildi]`:**
  - `2026-12-21`: 242 kayıt | `2026-12-20`: 328 kayıt | `2026-12-19`: 141 kayıt (`2026-12-19T08:30:48` itibarıyla).
  - `2026-12-18`, `2026-12-17`, `2026-12-15` (geçen hafta), `2026-11-22` (geçen ay), `2025-06-01`, `2024-06-01`, `2023-02-06`: tümü HTTP 200, **0 kayıt**.
  - **Sonuç:** API yalnızca son **~1000 depremlik döngüsel pencereyi** (~4,5 gün) tutuyor; tarihsel arşiv dönmüyor.
- **En Eski Dönen Tarih `[test edildi]`:** `2026-12-19T08:30:48` (23 Aralık 2026 itibarıyla).
- **Tarih Formatı ve Saat Dilimi `[belgelendi]`:** Resmi dokümantasyona göre format `YYYY-MM-DDThh:mm:ss` (veya `YYYY-MM-DD`), saat dilimi **UTC**.
- **Sorgu Limiti `[belgelendi]`:** Tek sorguda `limit` parametresi en fazla **1–1000** kayıt (`offset` ile sayfalama).
- **Yayınlanmış Kullanım Koşulları / Depolama Lisansı `[bilinmiyor]`:** API sayfasında açık lisans metni veya hız sınırı (rate limit) **bulunamadı**; kamu verisi olarak atıf ve yerel önbellekleme önerilmektedir.

## 2. EMSC (`seismicportal.eu`)

- **Resmi Koşullar Sayfası `[test edildi]`:** `https://www.seismicportal.eu/terms.html`
- **Yerel Depolama ve Ücretsiz Uygulamada Gösterim `[belgelendi]`:** İndirilen veri setleri ve ürünler **CC BY 4.0** lisanslıdır; atıf verilerek ücretsiz/ticari uygulamalarda kullanılabilir. Ancak veritabanının toplu kopyalanması (bulk-copying) izne tabidir:
  > *"All content on this website, including datasets, products, the website itself, data services, and databases, is protected by copyright and owned by EMSC-CSEM, unless otherwise stated."*
  > *"The website itself (including its design, text, software and layout), the data services, and the internal databases as such are not covered by the CC BY 4.0 license and remain protected by copyright. Reproducing or redistributing them in whole or in substantial part, for example mirroring the site or bulk-copying a database, requires prior written permission from EMSC-CSEM."* (`https://www.seismicportal.eu/terms.html`)
- **Zorunlu Atıf (Attribution) `[belgelendi]`:**
  > *"Credit: EMSC-CSEM SeismicPortal, https://www.seismicportal.eu"* (`https://www.seismicportal.eu/terms.html`)
- **İstek Sınırları (Limit & Rate Limit):**
  - Tek sorguda kayıt sınırı `[belgelendi]`: FDSNWS servisinde en fazla **20.000 olay/istek** (`https://www.seismicportal.eu/fdsn-wsevent.html`).
  - Dakika/gün bazlı hız sınırı (rate limit) `[bilinmiyor]`: **bulunamadı** (`terms.html` sayfasında sayısal rate limit yer almıyor).
