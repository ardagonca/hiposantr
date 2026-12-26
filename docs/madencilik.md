# Hiposantr — Veri Madenciliği Tasarım Şartnamesi

> **Temel İlke:** Uygulama yalnızca tarihsel ve güncel katalogları (**USGS 1900–günümüz tek zorunlu kaynak; EMSC M0 iznine bağlı koşullu ikinci kaynak; AFAD yalnız yakın dönem için isteğe bağlı**) istatistiksel olarak inceler; **hiçbir ekranda veya çıktıda deprem tahmini/öngörüsü iddiasında bulunmaz.**

## 0. Ortak Veri Sözleşmesi, Uzamsal Altyapı ve Oynatma Gerçekçiliği
- **Olay kaydı:** `(id, t_utc_s, lat, lon, depth_km, mag, mag_type, source)`. Koordinatlar yerel ENU `(x, y, z)` km uzayına çevrilir; $M_w, M_L, m_b, M_s$ ölçekleri dönüştürülmeden karıştırılmaz.
- **İndeksleme ve oynatma:** 2B/3B sorgular için `rstar`/`kiddo`, zaman için sıralı dizi + ikili arama kullanılır. 250 bin olayda her karede (33 ms) sıfırdan MBS+ZBZ+GK çalıştırmak gerçekçi değildir: analiz ayrı işçide debounce (150–250 ms) ve eski istek iptaliyle koşar; sabit $(M_c, b)$ kilitliyken ZBZ önceden hesaplı $\eta_j$ dizisinde $O(N)$ önek filtresiyle güncellenir.

---

## 1. Bölgesel ve Dönemsel Tamlık Büyüklüğü ($M_c$)
- **Formül:** Kümülatif olmayan büyüklük histogramı $h(m)$ ($\Delta M=0.1$) üzerinden:
  - *MAXC (Wiemer & Wyss 2000; `+0.2` düzeltmesi: Woessner & Wiemer 2005; Mignan & Woessner 2012):* $M_c^{\text{MAXC}} = \arg\max_m h(m) + c$.
  - *MBS (Cao & Gao 2002; Woessner & Wiemer 2005):* Artan $M_{co}$ eşikleri için $\hat{b}(M_{co})$ ve $\Delta M_{co}=0.5$ aralığındaki ($M_{co}, \dots, M_{co}+0.5$; 5 artım / 6 nokta) ortalama $\bar{b}(M_{co})$ hesaplanır; $|\bar{b}(M_{co}) - \hat{b}(M_{co})| \le \sigma_b(M_{co})$ sağlayan en küçük $M_{co}$ seçilir (sağlanmazsa belirsiz).
- **Girdiler:** Tek bölge, dönem ve bilinen büyüklük türü için `mag` dizisi, $\Delta M$.
- **Varsayılanlar:** $\Delta M=0.1$, $c=+0.2$ (Woessner & Wiemer 2005; Mignan & Woessner 2012). Proje örneklem eşikleri: ham $N<30$ ise `None`, $30\text{--}49$ ise MAXC+0.2, $N\ge 50$ ise MBS.
- **Kesinleştirilmiş uygulama kuralları:**
  - *Kutulama ve MAXC eşit-tepe kuralı (ZMAP7 `calc_McMaxCurvature.m`, Wiemer & Wyss 2000):* Büyüklükler $\Delta M=0.1$ merkezli $[m-0.05, m+0.05)$ kutularına (`round(m*10)/10`) atanır; birden fazla kutu aynı en yüksek frekansa sahipse **en büyük $m$ kutusu** (`find(..., 1, 'last')`) seçilir.
  - *MBS başlangıç ve adım eşiği (`proje kararı`; Cao & Gao 2002 ve Woessner & Wiemer 2005 sabit bir alt sınır dayatmaz):* $M_{co}$ taraması örneklemdeki **en küçük 0.1 kutusundan** (`min(mag)`) başlar; 6-nokta penceresinin ($M_{co}, \dots, M_{co}+0.5$) her noktasında $N(M \ge M_{co}+k\Delta M) \ge 5$ şartı aranır, koşulu sağlayan nokta yoksa sonuç belirsizdir (`None`).
- **Karmaşıklık ve indeks:** $O(N \log N)$ sıralama/histogram; ızgara hücresi + zaman dilimi ön-bölümlemesi (`rstar` veya H3).
- **Eski yıllar neden yanıltır / Tuzaklar:** 1900–1960 arası seyrek sismograf ağı nedeniyle $M_c \approx 5.0\text{--}6.5$ iken modern bölgesel ağlarda $M_c \le 1.5\text{--}2.5$'tir; tüm yüzyılı tek eşikle saymak yapay "deprem artışı" üretir. Büyük şok sonrası kısa süreli körlük (STAI) $M_c$'yi geçici yükseltir; çoklu kaynak birleşiminde çift kayıtlar elenmelidir.
- **Kullanıcı görünümü:** Zaman çizelgesinde $M_c(t)$ eğrisi, 3B haritada hücre bazlı $M_c$ ısı katmanı ve "$M < M_c$ olayları istatistikten hariç" uyarısı.

## 2. Ana Şok / Artçı Ayrımı (Deklasterleme)
- **Ana yöntem — Zaliapin & Ben-Zion (2013):** $t_j > t_i$ için en yakın komşu mesafesi ($t_{ij}$ **yıl**, $r_{ij}$ **km**, 2B episantr):
  $\eta_{ij} = t_{ij} r_{ij}^{d_f} 10^{-b m_i} = T_{ij} R_{ij}$, burada $T_{ij}=(t_j-t_i)10^{-q b m_i}$, $R_{ij}=r_{ij}^{d_f}10^{-(1-q)b m_i}$, $\eta_j = \min_{i:t_i<t_j}\eta_{ij}$. $\eta_j < \eta_0$ olan $j$ olayı $i$'ye bağlanır; her bağlı bileşendeki en büyük olay ana şok, öncekiler öncü, sonrakiler artçıdır.
- **Basit taban — Gardner & Knopoff (1974) / van Stiphout et al. (2012, CORSSA):** $L(M)=10^{0.1238 M + 0.983}$ km; $M<6.5$ için $T(M)=10^{0.5409 M - 0.547}$ gün, $M\ge 6.5$ için $T(M)=10^{0.032 M + 2.7389}$ gün. Büyüklüğe göre azalan sırada her ana şokun $[t_0, t_0+T(M)]$ ve 2B $L(M)$ penceresindeki küçük olaylar bağlanır.
- **Girdiler:** $M \ge M_c$ filtrelenmiş 2B `(t_yr, x_km, y_km, mag)` listesi, aynı örneklemden tahmin edilen $b$, $d_f$.
- **Varsayılanlar:** ZBZ için $q=0.5$, 2B episantr **$d_f=1.6$** (Zaliapin & Ben-Zion 2013), $b$ katalogdan MLE (hesaplanamazsa ZBZ üretilmez), $\eta_0$ bimodal $\log_{10}\eta$ dağılımındaki iki tepe arasındaki çukur (Zaliapin & Ben-Zion 2013). GK için yukarıdaki van Stiphout et al. (2012) analitik katsayıları.
- **Kesinleştirilmiş uygulama kuralları:**
  - *ZBZ yıl birimi ve sınır durumları:* $1\text{ yıl} = 365.25\text{ gün} = 31\,557\,600\text{ s}$ (Jülyen yılı; Zaliapin & Ben-Zion 2013 ve standart sismoloji kodları). Nedensellik gereği $t_i \ge t_j$ (aynı zaman damgalı $t_i = t_j$ dahil) aday ebeveyn dışı bırakılır (Zaliapin & Ben-Zion 2013). Çakışan episantr ($r_{ij}=0$) için $\log_{10} 0$ tekilliğini önlemek üzere $r_{ij} = \max(r_{ij}^{\text{ham}}, 10^{-3}\text{ km})$ tabanı uygulanır (`proje kararı`).
  - *ZBZ $\eta_0$ sayısal seçimi (Hicks 2011; Zaliapin & Ben-Zion 2013, Ek D):* $\log_{10}\eta$ dağılımına iki bileşenli Gauss karışımı uydurulur, iki bileşenin eşit olası olduğu nokta $\log_{10}\eta_0$ seçilir. Karışımın iki ortalama arasında gerçek bir çukuru yoksa sonuç belirsizdir (`None`) ve ZBZ kümelemesi üretilmez (`proje kararı`). Önceki `0.5` kutulu, $[1,2,1]/4$ yumuşatmalı histogram kuralı küçük dalgalanmaları çukur saydığı için 27 Aralık 2026'da bırakıldı ([ölçümler](dogrulama.md)).
  - *GK ana şok/artçı sırası ve büyüklük karşılaştırması:* GK tek-nesilli pencere yöntemidir; büyüklüğe göre azalan sırada (`(-mag, t_utc_s)`) işlenirken daha büyük bir şokun artçısı olarak işaretlenen olay havuzdan çıkarılır ve **tekrar ana şok olamaz** (Gardner & Knopoff 1974; van Stiphout et al. 2012, CORSSA; OpenQuake HMTK `GardnerKnopoffType1`). Eşit büyüklüklü çift şokları (doublet) yutmamak için katı küçüklük $M_j < M_i$, $0 \le t_j - t_i \le T(M_i)$ ve $r_{ij} \le L(M_i)$ kullanılır (`proje kararı`).
- **Karmaşıklık ve indeks:** Saf ZBZ $O(N^2)$; zaman penceresi üst sınırı + **2B** `rstar` budaması ile pratikte $O(N \log N \cdot k)$ (ancak $N>50.000$ iken 30 FPS canlı yeniden hesaplanamaz; §0 debounce/önek kuralı geçerlidir). GK, 2B `rstar` yarıçap sorgusuyla $O(N \log N)$.
- **Tuzaklar:** $t_{ij}$ saniye alınırsa $\log_{10}\eta$ sabit $+7.5$ kayar (yıl standardı korunmalıdır); $M_c$ değişimi $\eta_0$'ı kaydırır; büyük kırılmalarda noktasal $r_{ij}$ uzak artçıları koparabilir; GK sabit pencereleri çift şokları (doublet) tek kümeye ezebilir.
- **Kullanıcı görünümü:** 3B sahnede ana şok–artçı bağ ağaçları, $\log_{10} T$–$\log_{10} R$ iki-modlu saçılım grafiği ve "Arka plan / Kümelenmiş" filtresi.

## 3. Deprem Sürüsü (Swarm) Tespiti
- **Formül:** ZBZ bağlı bileşenleri ($n \ge N_{\min}$) için normalleştirilmiş zaman $u_k = (t_k - t_{\min})/(t_{\max}-t_{\min})$ üzerinden:
  - Zamansal çarpıklık: $\gamma_t = \frac{1}{n}\sum_{k=1}^n \left(\frac{u_k-\bar{u}}{s_u}\right)^3$, merkez zamanı $\bar{u} \in [0,1]$.
  - Büyüklük farkı: $\Delta m = M_{(1)} - M_{(2)}$ (en büyük iki olay); etkin süre $T_{80} = t_{q90} - t_{q10}$.
- **Girdiler:** ZBZ kümeleri (olay zamanları ve büyüklükleri).
- **Varsayılanlar:** $N_{\min}=20$, sürü aday eşiği: $|\gamma_t| \le 0.5$, $\bar{u} \in [0.35, 0.65]$, $\Delta m \le 0.8$ (ana şok–artçı dizilerinde $\Delta m \gtrsim 1.2\text{--}2.0$ ve yüksek pozitif $\gamma_t$, Zaliapin & Ben-Zion 2013).
- **Karmaşıklık ve indeks:** Küme başına $O(n \log n)$ (sıralama); kümeleme zaten R*-tree/ZBZ çıktısıdır.
- **Tuzaklar:** Eksik katalog (yüksek $M_c$) küçük olayları gizleyip sürüyü tekil şok gibi gösterebilir; çift şoklar düşük $\Delta m$ üretir, bu yüzden $\bar{u}$ ve $\gamma_t$ birlikte şart koşulmalıdır.
- **Kullanıcı görünümü:** 3B'de "Sürü / Ana Şok–Artçı" renk ayrımı, küme kartında $(\gamma_t, \bar{u}, \Delta m, T_{80})$ özeti ve zaman çizelgesinde kümülatif olay eğrisi.

## 4. $b$-Değeri, Belirsizlik ve Minimum Örneklem
- **Formül:** Aki (1965) ve Utsu (1965, 1966) gruplama düzeltmeli MLE:
  $\hat{b} = \frac{\log_{10} e}{\bar{M} - (M_c - \Delta M/2)}$, $\sigma_b = \frac{\ln(10)\,\hat{b}^2}{\sqrt{N(N-1)}}\sqrt{\sum_{i=1}^N (M_i - \bar{M})^2}$ (Shi & Bolt 1982).
- **Girdiler:** $M \ge M_c$ olay büyüklükleri, $\Delta M$, pencere/hücre tanımı.
- **Varsayılanlar:** $\Delta M=0.1$; proje örneklem sınıfları: $N<50$ maskeli, $50\text{--}99$ yalnız kaba tarama, $N \ge 100$ standart harita; yüksek kesinlik eşiği $N \ge 500$ (Nava et al. 2017: $N<100$ örneklerde belirgin yanlılık ve geniş $\sigma_b$).
- **Karmaşıklık ve indeks:** Kayan pencere veya `kiddo` $k$-en-yakın-komşu ($k \ge 100$) ile hücre başına $O(k)$, toplam $O(G \log N + G k)$.
- **Tuzaklar:** $M_c$ düşük tahmin edilirse $\hat{b}$ yapay düşer; karma büyüklük ölçekleri ($M_L, M_d, M_w$) eğimi bozar; $N<100$ örneklerde $\sigma_b$ genişleyip sahte "düşük $b$" lekeleri doğurur.
- **Kullanıcı görünümü:** 3B derinlik kesitinde $\hat{b} \pm \sigma_b$ renk haritası, Gutenberg–Richter log-doğrusal grafiği ve düşük-$N$ gri maskesi; kesinlikle "yaklaşan deprem" etiketi konmaz.

## 5. Fay Boyunca Aktivite Göçü
- **Formül:** Küme hiposantrları $\mathbf{x}_i \in \mathbb{R}^3$ kovaryans matrisinin en büyük özvektörü $\mathbf{v}_1$ (PCA doğrultu/strike ekseni) bulunur; başlangıç noktası $\mathbf{x}_0$'a göre 1B izdüşüm $s_i = (\mathbf{x}_i - \mathbf{x}_0)\cdot \mathbf{v}_1$ ve $R_i = |s_i|$.
  - Doğrusal göç: $R(t) = v t$ (dayanıklı Theil–Sen eğimi); gözenek-basıncı difüzyon zarfı: $R(t) = \sqrt{4\pi D t}$ (Shapiro et al. 1997, 90.–95. yüzdelik üst zarfından $D$ tahmini).
- **Girdiler:** Bir kümenin `(t, x, y, z)` kayıtları (tercihen göreli konumlu/yüksek doğruluklu).
- **Varsayılanlar:** $N_{\min}=30$, PCA doğrusallık eşiği $\lambda_1 / (\lambda_1+\lambda_2+\lambda_3) \ge 0.65$, zarf dilimi $\ge 10$ zaman kutusu, 95. yüzdelik üst zarf (Shapiro et al. 1997).
- **Karmaşıklık ve indeks:** PCA $3\times 3$ özdeğer $O(n)$, Theil–Sen $O(n \log n)$ (alt-örneklemle); `rstar` küme sınırlayıcı kutusu.
- **Tuzaklar:** Katalog derinlik hataları ($\pm 5\text{--}10$ km) 3B PCA eksenini saptırır (zayıf derinlikte 2B PCA kullanılmalı); çok kollu kırılmalarda tek eksen anlamsızlaşır; $r \propto t$ (sürünme) ile $r \propto \sqrt{t}$ (akışkan difüzyonu) ayrımı $R^2$/artık testiyle raporlanmalıdır.
- **Kullanıcı görünümü:** 3B'de fay doğrultusu boyunca zaman-renkli ok/iz ve 2B $R$–$t$ grafiğinde doğrusal hız $v$ ile $\sqrt{4\pi D t}$ difüzyon zarfı eğrisi.

## 6. Kendi Normalinden Sapan Bölgeler ve Yanlış Alarm Kontrolü
- **Formül:** Deklaster edilmiş ve $M \ge M_c$ sabitlenmiş katalogda, her hücrenin referans süresi $t_b$ ($N_b$ olay) ile hedef penceresi $t_a$ ($N_a$ olay) karşılaştırılır:
  - *$\beta$-istatistiği (Matthews & Reasenberg 1988):* $\hat{N}_a = (N_a+N_b)\frac{t_a}{t_a+t_b}$, $\beta = \frac{N_a - \hat{N}_a}{\sqrt{\hat{N}_a(1 - t_a/(t_a+t_b))}}$.
  - *$Z$-değeri (Habermann 1983):* $Z = \frac{r_a - r_b}{\sqrt{r_a/t_a + r_b/t_b}}$ ($r=N/t$).
  - *Çoklu test / FDR (Benjamini & Hochberg 1995):* $m$ aktif hücrenin iki yönlü $p_i = 2(1-\Phi(|\beta_i|))$ değerleri sıralanır; $p_{(k)} \le \frac{k}{m}q$ sağlayan en büyük $k$ ve altı işaretlenir.
- **Girdiler:** Deklaster edilmiş katalog, sabit $M_c$, ızgara hücreleri, $(t_b, t_a)$.
- **Varsayılanlar:** $t_b \ge 10$ yıl, $t_a \in [30, 365]$ gün, minimum hücre beklentisi $\hat{N}_a \ge 5$, BH-FDR $q=0.05$ (Matthews & Reasenberg 1988; Benjamini & Hochberg 1995).
- **Karmaşıklık ve indeks:** $O(N + m \log m)$; H3/ızgara ön-toplamları (prefix-sum zaman serisi).
- **Tuzaklar:** Deklasterleme yapılmazsa her artçı dizisi sahte alarm verir; ağ genişlemesiyle $M_c$ düşüşü yapay aktivasyon üretir; FDR uygulanmazsa $m=1000$ hücrede $\alpha=0.05$ ile ortalama 50 sahte sapma çıkar.
- **Kullanıcı görünümü:** Yalnızca FDR-onaylı hücrelerde "Tarihsel ortalamaya göre yüksek/düşük hız ($\beta, q$)" rozeti; uyarı dili kesinlikle "istatistiksel hız sapması" ile sınırlıdır.

---

## 7. Doğrulama Planı
### A. Bilinen Gerçeklikli Sentetik Kataloglar
1. **ETAS + Poisson Karışımı:** Bilinen $b=1.0$, $\Delta M=0.1$, zamanla değişen $M_c(t) \in \{4.5, 2.5\}$ ve bilinen ana/artçı etiketleriyle sentetik katalog üretilir. Beklenen: $|\hat{M}_c - M_c| \le 0.2$, $|\hat{b}-1.0| \le 2\sigma_b$ ($N\ge 500$), ZBZ ayrımında $F_1 \ge 0.85$.
2. **Sentetik Sürü & Difüzyon:** Bilinen $D=0.1\text{ m}^2/\text{s}$ ile $R \le \sqrt{4\pi D t}$ üretilmiş 500 olaylık kümede $|\hat{D}-D|/D \le 0.30$, $|\gamma_t| \le 0.4$.
3. **Boş Hipotez (Homojen Poisson):** 1.000 hücrede 100 tekrar; BH-FDR ($q=0.05$) sonrası ampirik yanlış keşif oranı $\le 0.05$ olmalıdır.

### B. Bilinen Deprem Dizileri (Literatür Kontrolü)
- **Kahramanmaraş 2023 ($M_w$ 7.8 Pazarcık + ~9 saat sonra $M_w$ 7.5 Elbistan):** v1'de USGS kesitinde ZBZ iki büyük şoku ve >500 km kırılma ağındaki artçı kümelerini ayırmalı, yüksek kayma zonlarında düşük $b$ eğilimi gözlenmelidir (literatürdeki 32.000+ olay yüksek çözünürlüklü kataloga aittir, USGS sayısıyla zorla eşitlenmez; logaritmik göç kontrolü v2'dedir).
- **İzmit 1999 ($M_w$ 7.4) – Düzce ($M_w$ 7.1, 87 gün sonra):** v1'de USGS kesitinde olay sırası, genel artçı $b \approx 1.0 \pm 0.1$ ile yüksek kayma/doğu geçiş zonunda $b \approx 0.6\text{--}0.8$ değişimi incelenir (Bayrak & Öztürk 2004; Görgün et al. 2009); doğu ucu artçı göçü (Bulut et al. 2007; Barka et al. 2002) v2'de doğrulanır.
- **Cahuilla Sürüsü (2016–2019, Güney Kaliforniya — Ross et al. 2020, v2):** ~4 yıl, ~18.250–22.000 olay (yüksek çözünürlüklü katalog), $M_{\max}=4.4$; sürü dedektörü simetrik zaman dağılımı ve küçük $\Delta m$ ile "sürü" etiketi vermeli, göç modülü ~5 m/gün yavaş yayılımı ve $b \ge 1.0$ eğilimini yakalamalıdır.

---

## 8. v1 Kapsamına Alınacak 3 Yöntem
1. **Bölgesel ve Dönemsel $M_c$ (MAXC+0.2 / MBS):** Tüm alt akışların veri hijyeni kapısıdır; $M_c$ olmadan 1900–günümüz kataloğu yanıltıcı olur.
2. **Ana Şok / Artçı Ayrımı (ZBZ + GK tabanı):** 3B zaman çizelgesinde ham kataloğu anlamlı dizilere bölen çekirdek madencilik katmanıdır; sürü ve hız-sapma analizleri bunun çıktısına dayanır.
3. **Aki–Utsu $b$-Değeri ($\sigma_b$ ve $N_{\min}$ maskesiyle):** Düşük hesaplama maliyetiyle yüksek bilimsel değer sunar ve 3B haritada en temel istatistiksel katmanı oluşturur.
*(Sürü tespiti, fay göçü ve FDR hız sapması v1 çıktılarının üzerine v2'de eklenir.)*

## Kaynaklar (Taranan Literatür)
- Wiemer & Wyss (2000), *BSSA*; Cao & Gao (2002); Woessner & Wiemer (2005), *BSSA*; Mignan & Woessner (2012), *CORSSA*.
- Zaliapin & Ben-Zion (2013), *JGR*; Gardner & Knopoff (1974), *BSSA*; van Stiphout, Zhuang & Marsan (2012), *CORSSA*; Aki (1965); Utsu (1965, 1966); Shi & Bolt (1982); Nava et al. (2017).
- Shapiro et al. (1997); Habermann (1983); Matthews & Reasenberg (1988); Benjamini & Hochberg (1995).
- Barka et al. (2002); Bayrak & Öztürk (2004); Bulut et al. (2007); Görgün et al. (2009); Ross et al. (2020), *Science*.
