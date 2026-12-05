# Q-Converter

> Hafif, hızlı ve kapsamlı **dosya & veri dönüştürücü** masaüstü uygulaması.
> Rust + [egui](https://github.com/emilk/egui) (GPU/OpenGL) ile yazıldı — Electron yok, webview yok, Qt çalışma zamanı yok.

**Geliştirici:** Quotient · **Depo:** https://github.com/Quotient52/Q-Converter

---

## Neden Rust + egui?

| | Q-Converter (Rust/egui) | Electron tabanlı dönüştürücüler |
|---|---|---|
| Kurulum boyutu | ~12–18 MB (tek `.exe`) | 150–250 MB |
| Boşta RAM | ~40–60 MB | 300–600 MB |
| Başlangıç süresi | < 1 sn | 2–5 sn |
| Arayüz | GPU ile çizilen 60 fps | HTML/DOM |
| Ek çalışma zamanı | Windows DLL'leri | Chromium + Node.js |

Dönüşüm işleri **iş parçacığı havuzunda** (varsayılan: mantıksal çekirdek sayısı, en fazla 8) çalışır; büyük dosyalarda arayüz donmaz. Görsel kodlama/kod çözme `image` + `resvg` (saf Rust), ses/video `ffmpeg` üzerinden çok çekirdekli yapılır.

---

## Özellikler

- **Sürükle-bırak** ve “Bilgisayardan Dosya Seç” / “Klasör Seç”
- **Simple / Advanced mod**: Simple yalnızca “neyi neye” dönüştürür; Advanced tüm ince ayarları açar
- **Animasyonlu modern arayüz**: gradient butonlar, yumuşak geçişler, canlı ilerleme çubukları, ambient glow
- **Sistem fontu** (Windows’ta Segoe UI): hem arayüzde hem PDF çıktısında tam Türkçe karakter desteği
- **Toplu dönüşüm** (500 dosyaya kadar), her dosya için canlı yüzdelik ilerleme
- **Modern arayüz**: koyu/açık tema, 5 vurgu rengi, yuvarlatılmış köşeler, yumuşak geçişler
- **Çoklu iş parçacığı**: arayüz hiç donmaz, ilerleme `mpsc` kanalları ile akar
- **Ayarlar** `%APPDATA%\Q-Converter\settings.json` içinde saklanır
- **GitHub Releases otomatik güncelleme**: sürüm kontrolü + sessiz kurulum
- **Windows bağlam menüsü** (“Q-Converter ile aç”) ve komut satırı dosya argümanları
- **Kırpma (crash) günlüğü**: `%APPDATA%\Q-Converter\crash.log`

### Desteklenen dönüşümler

| Kategori | Kaynak | Hedef |
|---|---|---|
| **Görsel** | PNG, JPG/JPEG, WEBP, BMP, GIF, TIFF, ICO, SVG, TGA, PNM, QOI | PNG, JPG, WEBP, BMP, GIF, TIFF, ICO, TGA, PNM, QOI, SVG\*, **PDF** |
| **Belge** | PDF, DOCX, TXT, MD, HTML, RTF | PDF, TXT, MD, HTML, DOCX |
| **Veri / Tablo** | JSON, YAML, XML, CSV, TSV, XLSX, XLS, XLSB, ODS | JSON, YAML, XML, CSV, TSV, XLSX |
| **Ses / Video** | MP3, WAV, FLAC, AAC, M4A, OGG, OPUS, MP4, MKV, AVI, MOV, WEBM, WMV, FLV, TS, GIF | MP3, WAV, FLAC, AAC, M4A, OGG, OPUS, MP4, MKV, WEBM, AVI, MOV, GIF, PNG/JPG (kare) |
| **Arşiv** | ZIP, JAR, TAR, TAR.GZ, TGZ, GZ | ZIP, TAR, TAR.GZ + **çıkarma** (zip-slip korumalı) |

\* Raster → SVG dönüşümü PNG'yi base64 `<image>` olarak gömen **geçerli bir SVG** üretir (sahte vektörleştirme yapmaz).

Görsel dönüşümlerinde isteğe bağlı **yeniden boyutlandırma** (en uzun kenar) ve **kalite** ayarı, seste **bit hızı**, videoda **CRF**, arşivlerde **sıkıştırma seviyesi** bulunur.

---

## Mimari

```
src/
├── main.rs              # pencere, ikon, panic günlüğü, CLI argümanları
├── app.rs               # egui arayüzü + iş kuyruğu + sürükle-bırak
├── theme.rs             # renk paleti, tipografi, widget stilleri
├── settings.rs          # JSON ayarlar (%APPDATA%)
├── update.rs            # GitHub Releases kontrolü + indirme + sessiz kurulum
├── formats.rs           # biçim kayıt tablosu (kategori, kaynak/hedef)
└── engine/
    ├── mod.rs           # JobSpec, dönüşüm dağıtıcısı, çıktı adlandırma
    ├── image_conv.rs    # image + resvg + PDF gömme
    ├── doc_conv.rs      # PDF/DOCX/TXT/MD/HTML/RTF metin çıkarımı
    ├── docx.rs          # bağımlılıksız DOCX okuyucu/yazıcı (zip + XML)
    ├── pdf_writer.rs    # ~250 satırlık PDF üreteci (metin + JPEG sayfa)
    ├── html_md.rs       # Markdown ⇄ HTML ⇄ düz metin
    ├── data_conv.rs     # JSON ⇄ YAML ⇄ XML ⇄ CSV/TSV ⇄ XLSX
    ├── media_conv.rs    # ffmpeg sarmalayıcı + gerçek ilerleme takibi
    ├── archive_conv.rs  # ZIP/TAR/GZ okuma-yazma ve güvenli çıkarma
    └── text_util.rs     # UTF-8/UTF-16/CP1254 kod çözme, satır sarma
```

İş akışı:

1. `app.rs` dosyaları listeye ekler, hedef biçimi belirler.
2. “Dönüştür” → her dosya için `JobSpec` üretilir ve `mpsc` kuyruğuna yazılır.
3. N adet worker thread `engine::run_job` çağırır, ilerlemeyi kanaldan gönderir.
4. UI her karede kanalı boşaltır, satır bazlı ilerleme çubuklarını günceller.

---

## Gereksinimler

| Araç | Sürüm | Not |
|---|---|---|
| Rust | 1.80+ (stable) | `rustup` ile kurulur |
| Windows | 10/11 | MSVC araç zinciri önerilir |
| FFmpeg | 6+ | **Yalnızca ses/video için**, isteğe bağlı |
| Inno Setup | 6 | Yalnızca `Setup.exe` üretmek için |

FFmpeg kurulumu:

```powershell
winget install Gyan.FFmpeg
# veya: https://www.gyan.dev/ffmpeg/builds/ adresinden indirip PATH'e ekleyin
```

Uygulama FFmpeg'i şu sırayla arar: ayarlardaki yol → `PATH` → uygulamanın yanındaki `ffmpeg.exe` / `ffmpeg\bin\ffmpeg.exe`.

---

## Derleme

### 1) MSVC ile (önerilen)

```powershell
# Visual Studio Build Tools + "Desktop development with C++" kurulu olmalı
rustup default stable-x86_64-pc-windows-msvc
cargo build --release
# çıktı: target\release\q-converter.exe
```

### 2) MSYS2 / MinGW ile (bu depoda doğrulanan yol)

```powershell
rustup default stable-x86_64-pc-windows-gnu
$env:Path = "C:\msys64\ucrt64\bin;$env:Path"   # gcc + windres
cargo build --release
```

> Depodaki `.cargo/config.toml` GNU hedefi için `gcc` linker'ını seçer. MSVC ile derliyorsanız bu dosyayı silebilirsiniz.

### Geliştirme modunda çalıştırma

```powershell
cargo run
cargo test          # birim testleri (PDF, DOCX, CSV/XLSX, arşiv, sürüm…)
```

İkonu yeniden üretmek için:

```powershell
powershell -ExecutionPolicy Bypass -File tools\make-icon.ps1
```

---

## Paketleme (`Setup.exe`)

```powershell
cargo build --release

# Inno Setup 6 kurulu olmalı: winget install JRSoftware.InnoSetup
$env:QCONV_VERSION = "1.0.0"
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\q-converter.iss
# çıktı: installer\Output\Q-Converter-1.0.0-Setup.exe
```

Kurulum: `q-converter.exe`, kısayollar, isteğe bağlı masaüstü simgesi ve “Q-Converter ile aç” sağ tık menüsü. Yönetici izni gerekmez (kullanıcı dizinine kurulur).

---

## Otomatik güncelleme

- Uygulama açılışta (ayarlardan kapatılabilir) veya “Güncelleme” düğmesiyle
  `https://api.github.com/repos/Quotient52/Q-Converter/releases/latest` adresini sorgular.
- `tag_name` yerel sürümden büyükse sürüm notları gösterilir.
- “İndir ve Yükle” → `*-Setup.exe` varlığı geçici dizine indirilir (ilerleme çubuklu) →
  Inno Setup sessiz modda (`/VERYSILENT /CLOSEAPPLICATIONS /NORESTART`) başlatılır ve uygulama kapanır.

Yeni sürüm yayınlamak için tek gereken etiketi göndermek:

```powershell
git tag v1.0.1
git push origin v1.0.1
```

`.github/workflows/release.yml` testleri çalıştırır, release derlemesini alır, Inno Setup ile
`Q-Converter-<sürüm>-Setup.exe` üretir ve GitHub Releases'e yükler. `ci.yml` ise her
push/PR'da format, clippy, test ve release derlemesini doğrular.

---

## Ayarlar ve dosyalar

| Yol | İçerik |
|---|---|
| `%APPDATA%\Q-Converter\settings.json` | tema, vurgu rengi, thread sayısı, kalite, FFmpeg yolu |
| `%APPDATA%\Q-Converter\crash.log` | beklenmedik hata günlüğü |

Ayarlar insan tarafından okunabilir JSON'dur; silmek uygulamayı fabrika ayarlarına döndürür.

---

## Sınırlamalar (şeffaflık)

- **PDF üretimi**: sistem TrueType fontu (Windows’ta Segoe UI) PDF’e gömülür (Type0/Identity-H + ToUnicode).
  Böylece `ş, ğ, ı, İ, ç, ö, ü, ₺` dahil tüm karakterler doğru yazılır, metin seçilebilir/aranabilir olur.
  Sistem fontu bulunamazsa eski Helvetica/WinAnsi yolu (transliterasyon) devreye girer.
- **DOCX**: metin/paragraf düzeyinde dönüşüm yapılır (tablo, resim, stil aktarılmaz).
- **PDF → DOCX/TXT**: yalnızca gömülü metin katmanı çıkarılır; taranmış PDF'lerde boş çıkar.
- **Arşivler**: ZIP, TAR, TAR.GZ desteklenir; 7z/RAR için harici araç gerekir.
- **Ses/Video**: FFmpeg kurulu değilse kategori kapalıdır; arayüz bunu bildirir.
- **Animasyonlu GIF**: durağan görsel çıktılarında ilk kare kullanılır.

---

## GitHub'a gönderme

Depo bu makinede `main` dalı ve ilk commit ile hazır:

```powershell
git remote add origin https://github.com/Quotient52/Q-Converter.git
git push -u origin main

# İlk sürümü yayınla (CI Setup.exe üretir ve Release'e ekler)
git tag v1.0.0
git push origin v1.0.0
```

---

## Lisans

MIT — ayrıntılar için [LICENSE](LICENSE).

