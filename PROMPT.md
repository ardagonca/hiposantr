# Kodlama ajanına ortak talimat

Bu bölümü ve aşağıdan yalnız seçilen görev bloğunu kullan.

Deprem Dedektifi, Windows 11 için ücretsiz, sunucusuz, tek Rust paketli yerel katalog inceleme uygulamasıdır. eframe/egui + wgpu ile gerçek derinlikte 3B oynatma, DuckDB ile yerel geçmiş ve izinli Parquet aktarımı sağlar. Zaman değiştikçe kümeler ve Mc eşiğiyle hesaplanan b birlikte güncellenir. Hiçbir ekran veya çıktıda deprem tahmini iddiası kullanma.

Önce proje kökündeki PLAN.md, docs/mimari.md ve docs/madencilik.md dosyalarını oku. Kapsam, kaynak sırası ve aşamalarda PLAN.md geçerlidir. Mimariyi uygulama ayrıntıları, madencilik §§0–2, 4, 7A.1, 7B’nin ilk iki dizisi ve §8’i yöntemler için kullan.

- v1’in tek deprem kataloğu USGS’dir. AFAD uç noktası testlerde yalnızca son yaklaşık 1.000 olayı (4,5 gün) döndürdü ve açık lisans metni bulunamadı. EMSC veri setleri atıfla CC BY 4.0 kapsamındadır. Veritabanının toplu kopyalanması önceden yazılı izin gerektirdiğinden EMSC ancak sonraki sürümlerde değerlendirilebilir. Her ikisi de v1 kapsamı dışındadır.
- Tek bölge, dönem ve bilinen büyüklük türü için ΔM=0,1 kullan. Ham N<30 ise Mc yok, 30–49 için MAXC+0,2, N≥50 için ΔM_co=0,5 aralıklı MBS (iki uç dahil altı nokta) kullan. Kararlılık sağlanmazsa sonucu belirsiz göster.
- M≥Mc sonrasında N<50 ise b maskeli, 50–99 yalnız kaba tarama, N≥100 standart harita, N≥500 yüksek kesinlik sınıfıdır. Aki–Utsu b ile Shi–Bolt σb ve N birlikte gösterilir.
- Zaliapin–Ben-Zion (ZBZ) için yıl cinsinden zaman farkı, km cinsinden 2B episantr uzaklığı, q=0,5, d_f=1,6 ve aynı örneklemden hesaplanan b kullan. η₀ için log₁₀η dağılımındaki iki tepe arasındaki çukuru seç. b veya çukur belirlenemiyorsa ZBZ sonucu verme. Gardner–Knopoff (GK) aynı M≥Mc örnekleminde bağımsız karşılaştırmadır.
- Sürü, göç ve FDR analizlerini ekleme. M≥4,5 ölçüm filtresini sabit Mc yapma. Oluş zamanı ile yerel bilgi zamanını ayır.

## Çalışma kuralları

- Bir seferde yalnız bir aşama uygula. Önkoşul kabul edilmediyse dur. İlgili en küçük değişikliği yap. Başka özellik, ilgisiz düzenleme veya sonraki aşamayı ekleme.
- Veri, bilimsel sabit, izin veya test sonucu uydurma. Sentetik örnekleri etiketle, parametrelerini ve tohumunu kaydet. Bilgi eksikse dur, eksik olguyu ve gereken kanıtı açıkça sor.
- Her aşamada PLAN’daki kabul ölçütlerini ve ilgili mimari testlerini çalıştır. Raporlamadan önce sırayla cargo fmt, cargo clippy ve cargo test çalıştır. Çalışmayan kontrolü gerekçesiyle bildir, başarı sayma.
- Zor uygulama işleri Codex’e, küçük işler Gemini’ye önerilir. Claude yalnız ikisi de başarısız olursa kullanılabilir.

## Rapor biçimi

1. Aşama adı ve sonuç (tamamlandı, eksik veya engelli).
2. Değişen dosyalar ve her değişikliğin gerekçesi.
3. Üç Cargo kontrolünün ayrı sonuçları ve varsa uyarılar.
4. Her kabul ölçütü için beklenen, gözlenen, kanıt ve tekrar adımları.
5. Eksik olgular, riskler ve varsa tek somut soru. Sonraki aşamaya geçme.

## Tek tek kopyalanacak görevler

### M0 — Kaynak kararları ve pencere

> Yalnız M0 — Kaynak kararları ve pencere görevini yürüt. Önkoşul yok. M0 kaynak soruları [kaynak incelemesiyle](docs/kaynaklar.md) sonuçlandı. Rust sürümlerini kilitle, üç sentetik noktalı pencereyi yeniden boyutlandırarak doğrula. Ortak kontrolleri çalıştır ve belirtilen biçimde raporla.

### M1 — Gerçek depremlerle 3B sahne

> Yalnız M1 — Gerçek depremlerle 3B sahne görevini yürüt. M0 kabulünü doğrula. 06.02.2023 UTC, 35–43°K ve 25–46°D kutusundan gerçek USGS olayları al. Döndürülebilen 3B sahnede gerçek derinlikle çiz. İki kimliğin konumunu ve derinliğini ham yanıtla karşılaştır. Ortak kontrolleri çalıştır ve belirtilen biçimde raporla.

### M2 — Kesintiye dayanıklı katalog

> Yalnız M2 — Kesintiye dayanıklı katalog görevini yürüt. M1 kabulünü doğrula. Yıllık veya küçük USGS dilimlerini DuckDB’ye atomik yaz. 19.000 üstü sayımda, 20.000 sonuçta ve tekrarlayan 503’te böl. 429, kesinti ve yeniden başlatmayı sına. Kesintisiz koşuyla aynı kayıtları ve ağsız açılışı göster. Ortak kontrolleri çalıştır ve belirtilen biçimde raporla.

### M3 — Revizyonlar ve Parquet aktarımı

> Yalnız M3 — Revizyonlar ve Parquet aktarımı görevini yürüt. M2 kabulünü doğrula. USGS için 24 saat örtüşmeli güncellemeyi, A→B→A geçmişini ve bilgi kesitini uygula. Tekrar indirmede satır eklenmediğini ve Parquet kopyasının geri okunduğunu göster. Ortak kontrolleri çalıştır ve belirtilen biçimde raporla.

### M4 — Zaman çizelgesi ve tamlık

> Yalnız M4 — Zaman çizelgesi ve tamlık görevini yürüt. M3 kabulünü doğrula. Kıyı, fay, seçim, derinlik kesiti ve oynatmayı bağla. Mc’yi imleçle yenile. 29/30 ve 49/50 sınırlarını, eksik derinliği, geri sarınca aynı kimlikleri ve Mc’yi, sentetik mutlak hata ≤0,2 hedefini doğrula. Ortak kontrolleri çalıştır ve belirtilen biçimde raporla.

### M5 — Dinamik kümeler ve b-değeri

> Yalnız M5 — Dinamik kümeler ve b-değeri görevini yürüt. M4 kabulünü doğrula. Aki–Utsu b±σb, N, ZBZ kümeleri ve GK karşılaştırmasını aynı imlece bağla. 150–250 ms debounce, eski işlerin iptali ve Mc ile b kilitliyken ηⱼ önbelleğinde O(N) önek filtresini doğrula. 500 ms hedefini yalnız filtre ve histograma uygula. Geri sarma ve ileri oynatmayı toplu hesapla karşılaştır. PLAN’daki sentetik eşikleri, örneklem sınırlarını, iki gerçek diziyi ve mimarideki dört performans hedefini ölç. Arayüz ve çıktılarda tahmin iddiası bulunmadığını denetle. Ortak kontrolleri çalıştır ve belirtilen biçimde raporla.
