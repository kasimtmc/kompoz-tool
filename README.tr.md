# kompoz

[English](README.md)

`kompoz`, Rust uygulama platformu [KompozR](https://github.com/kasimtmc/KompozR)'ın komut satırı aracıdır. Yeni
uygulama oluşturur, KompozR kütüphanelerini ekler ve çıkarır, uygulamayı kaynakları değiştikçe yeniden çalıştırır,
denetler, önizler, her platform için paketler. Araç zincirini ve uygulamanın dağıttığı lisansları raporlar, bazı
kütüphanelerin istediği Rust dışı hazır parçaları kurar.

```sh
cargo install --path crates/kompoz-tool     # bu depodan (crates.io'dan sonra: `cargo install kompoz-tool`)
kompoz new uygulamam --android
cd uygulamam
kompoz add media camera
kompoz dev                                  # masaüstü; `kompoz dev web`, `kompoz dev android`
kompoz package linux                        # ya da windows, macos, android, web
kompoz doctor
```

## Yapı

| Crate | Ne olduğu |
| --- | --- |
| `crates/kompoz-tool-core` | Aracın tamamı, bir Rust API'si olarak. Her komut bir modüldür (`new`, `add`, `doctor`, `licenses`, `repository`, `package`, `dev`, `check`, `preview`, `web`, …). KompozR'ın düzenleyici eklentileri ve geliştirici araçları bunu ya da `--json` ile `kompoz` programını kullanır. |
| `crates/kompoz-tool` | `kompoz` programı: çekirdeğin üstünde ince bir komut satırı. |

Araç, KompozR'ın hiçbir crate'ine bağlanmaz. KompozR hakkında bilmesi gereken her şeyi uygulamanın çözülmüş
bağımlılık grafiğinden (`cargo metadata`, `cargo tree`) okur:

- çatı crate'in `libraries.txt` dosyası (her crate'in hangi kütüphaneye ve özelliğe ait olduğu)
- her crate'in `[package.metadata.kompoz]` bölümü
- crate'lerin yanındaki `android/` Gradle modülleri ve izinleri
- KompozR'ın LICENSE ve NOTICE dosyaları

Bu sayede tek bir araç, uygulamanın kullandığı her KompozR sürümüyle çalışır. KompozR'ın yoldan, Git'ten ya da
crates.io'dan gelmesi fark etmez.

Aracın bu dosyalar için kendi ayrıştırıcısı yoktur. Onları KompozR'ın kendi koduyla, yalnızca std kullanan
`kompoz-api-index` crate'iyle okur (tablo için `libraries`, bir uygulamanın derlemesindeki crate'ler için `linked`,
hazır Android köprülerinin dizini için `bridges`, sürümler için `compat`); bu crate çalışma alanının `Cargo.toml`
dosyasında sabitlenmiştir. Bir dosya, biçiminin sürümünü ilk kaydında söyler (`format <ana>.<alt>`) ve araç onu
*okuyucu* olarak okur:

- daha yeni bir alt sürümün dosyası okunur, aracın bilmediği kayıt türleri atlanır;
- daha yeni bir ana sürümün dosyası reddedilir ve hata aracın güncellenmesini söyler;
- bu kaydı olmayan tablo KompozR 0.4.0'ınkidir (biçim 1.0).

## Komutlar

- **`kompoz new <ad> [--kotlin | --rust] [--android] [--web] [--framework <kaynak>]`**: Yeni bir uygulama oluşturur.
  KompozR'ın nereden alınacağını `--framework` belirler:
  - `path:<checkout>`
  - `git[:<url>#tag=…|branch=…|rev=…]`
  - `crates-io[:<sürüm>]`

  KompozR crates.io'ya çıkana kadar varsayılan kaynak, aracın tanıdığı sürümün Git etiketidir
  (`framework::PUBLISHED`).
- **`kompoz new --library <ad> [--path <klasör>] [--framework <kaynak>]`**: KompozR üzerine yeni bir kütüphane oluşturur: manifesti (`part = "library"`, çalıştığı çekirdek), `prelude`'u ile bir composable, ekransız bir test. Uyduğu kurallar KompozR'ın [kütüphaneler](https://github.com/kasimtmc/KompozR/blob/main/docs/reference/tr/libraries.md) sayfasındadır.
- **`kompoz add <kütüphane | özellik | crate[@sürüm]>…`**: Kütüphane ekler.
  - **Cargo.toml:**
    - Uygulama çatı crate'i (`kompoz`) kullanıyorsa kütüphanenin özelliği `kompoz`'un `features` listesine
      eklenir.
    - Kullanmıyorsa kütüphanenin crate'leri, uygulamanın öteki KompozR crate'leriyle aynı kaynaktan eklenir.
    - Başka her crate `cargo add` ile eklenir.
    - Cargo.toml'daki yorumlar ve düzen korunur.
  - **Uyumluluk:** Çözülen grafik uyumluluk için denetlenir. Uygulamanın çekirdeğiyle uyuşmayan bir kütüphane geri
    çıkarılır ve ne yapılacağı söylenir. `--force` verilirse kütüphane yine de tutulur.
  - **Android:** Kütüphaneyle gelen Android modülleri ve izinler bildirilir.
  - **Hazır parçalar:** Kütüphanenin ana makinede ve her `--target` için istediği parçalar indirilir. Araç önce neyi
    indireceğini söyler ve `--yes` verilmediyse onay ister. `--no-fetch` indirmeyi atlar.
  - `--dry-run` ve `--json` seçenekleri vardır.
- **`kompoz remove <kütüphane | özellik | crate>…`**: `add` komutunun tersidir.
  - Kütüphaneyi açan özellikler de kaldırılır.
  - Giden modüller ve izinler bildirilir.
  - Uygulamanın kendi izinlerinden yalnızca o kütüphanenin istediği izinler bildirilir.
  - Artık hiçbir şeyin istemediği hazır paketler bildirilir.
- **`kompoz dev [desktop | web | android]`**: Uygulamayı çalıştırır, kaynaklar değiştikçe yeniden başlatır ya da
  yeniler.
- **`kompoz check`**: `cargo check` çalıştırır, hataları Kotlin sözdizimli satırlarda gösterir (`kompoz-lsp` ile).
- **`kompoz preview …`**: Uygulamanın önizlemelerini listeler ve çizer.
- **`kompoz web build | serve`**: Uygulamayı web için derler ya da sunar.
- **`kompoz package linux | windows | macos | android | web [--check]`**: Dağıtılacak paketi oluşturur: AppImage,
  Flatpak, .deb, .rpm, AUR, MSIX/zip, .app/.dmg, APK/AAB ya da bir web klasörü. Kendi `android/` klasörü olmayan
  uygulamaya, hedef klasöründe bir Gradle projesi üretilir.
- **`kompoz windows-dist [<paket>]`**: Uygulamayı Windows için bir klasör olarak dizer.
- **`kompoz licenses [--json] [--out <klasör>] [--target <üçlü>]`**: Hedef için çözülmüş grafikten uygulamanın
  dağıttıklarının lisanslarını listeler:
  - her crate'in lisansı ve lisans dosyaları
  - PATENTS dosyaları
  - KompozR'ın LICENSE ve NOTICE dosyaları
  - pakete giren sistem kütüphaneleri
  - kurulu hazır paketler
- **`kompoz doctor [--json] [--sysinfo [--run]] [--install <parça>…] [--update] [--yes]`**: Araç zincirini
  raporlar:
  - Rust ve hedefleri
  - Android SDK, NDK ve cargo-ndk
  - web için nightly ve tarayıcılar
  - Windows çapraz bağlayıcısı ve yazılım Vulkan'ı
  - Linux paketleme araçları ve kütüphaneleri
  - macOS araçları
  - kompoz-lsp
  - hazır paketler

  Uygulamanın klasöründe çalıştırılırsa uygulamanın KompozR paketlerinin birbiriyle uyumlu olup olmadığını da
  denetler. `--install` ve `--update` çalıştıracakları komutları gösterir ve yalnızca onay alınca (ya da `--yes`
  ile) çalıştırır. `--sysinfo`, bir hata raporunun istediği bilgileri yazdırır: sistem, işlemci, bellek, her GPU
  ve sürücüsü, ekran, medya motorları, araç takımı; uygulamanın klasöründe onun KompozR'ı ve kütüphaneleri
  (`--run`: uygulamanın kendi `KOMPOZ_INFO` raporu da; `--json`).
- **`kompoz packages list | install | remove | update | archive`**: Hazır paket deposunu ve yerel deposunu yönetir.

## Uyumluluk bilgisi

`kompoz doctor` ve `kompoz add`, her KompozR paketinin şu bölümünü KompozR'ın tanımladığı gibi okur (araç,
KompozR'ın kendi okuyucusunu, `kompoz-api-index`'in `compat` modülünü kullanır):

```toml
[package.metadata.kompoz]
part = "library"         # "core" (çekirdeğin bir crate'i), "library" (ek kütüphane) ya da "tool"
core = "0.3.0"           # kütüphaneler ve araçlar: çalıştığı KompozR çekirdekleri (Cargo sürüm koşulu)
```

- Bir paketin kardeş kütüphanelerinden istediği sürümler, sıradan Cargo bağımlılıklarıdır.
- Çatı crate `kompoz`, Cargo.toml'unun yanında iki dosya taşır:
  - `kompoz-set.txt`: sınanmış takım; bir sürümün bütün paketleri, birlikte sınanan sürümleri ve her crate'in ait
    olduğu kütüphane.
  - `compat-matrix.txt`: KompozR'ın CI'ının birlikte derlediği her (paket sürümü, çekirdek sürümü) çifti.
- Bir kütüphanenin adı sınanmış takımdan gelir. Takımda olmayan üçüncü taraf bir kütüphane, crate'inin adıyla
  anılır.
- Bir kütüphane uygulamanın çekirdeğiyle çalışmıyorsa araç, o çekirdekle sınanmış en yeni sürümünü önerir. Öyle
  bir sürüm yoksa kütüphanenin sınandığı çekirdekleri söyler.
- `add`, bir kütüphanenin crate'ini crates.io sürümüyle yazarken uygulamanın çekirdeğiyle sınanmış en yeni sürümü
  seçer.
- `core` belirtmeyen bir paket "belirtilmemiş" olarak raporlanır, hiçbir zaman "uyumlu" denmez. Uyumlu olduğu
  belirtilip hiç birlikte derlenmemiş bir çift "sınanmamış" olarak raporlanır.

## Hazır paketler

Bazı kütüphaneler, platformun vermediği Rust dışı parçalara ihtiyaç duyar:

- Linux'ta `media` için parça parça GStreamer
- `webview` için üç mimaride WPE WebKit
- libmpv
- Windows için Mesa lavapipe ve Vulkan yükleyicisi

Bu parçalar bir kez derlenir ve bu deponun GitHub sürümlerinde (`packages-1`) dosya olarak yayımlanır.

**Depo yapısı:**

- Bir depo, bir `index.json` (biçim 1) ile her paket ve hedef için bir `.tar.gz` arşivinden oluşur.
- `index.json` her paket için şunları listeler: ad, sürüm, revizyon, lisans, hangi kütüphaneler için olduğu,
  bağımlılıkları ve arşivleri (hedef, dosya, boyut, SHA-256).
- Her arşiv `kompoz-package.json`, `lib/`, `bin/` ve `share/licenses/<ad>/` içerir.

**Güvenlik denetimleri:**

- Arşivin SHA-256 özeti, hiçbir şey açılmadan önce denetlenir.
- Klasörün dışına çıkan yollar reddedilir.

**Kurulum:**

- Paketler kullanıcıya özel bir depoya kurulur: `$KOMPOZ_PACKAGES_HOME`, yoksa `<veri klasörü>/kompoz/packages`.
- Yerleşim `<hedef>/<ad>/` biçimindedir.
- Yeni sürüm eskisinin yanına açılır, ardından eskisinin yerine geçer.
- `kompoz package` ve `kompoz dev` kurulu paketleri burada bulur.

**Başka kaynaklar ve indirme:**

- `--repository <klasör>` (ya da `KOMPOZ_PACKAGES`), paketleri bir klasörden kurar. Bu, ağ olmadan çalışırken ve
  sınamalarda işe yarar.
- `kompoz packages archive`, bir klasörden arşivi ve onun dizin kaydını oluşturur.
- İndirmeler `curl` ile yapılır ve SHA-256 özetlerine göre önbelleğe alınır.
- İstenmedikçe hiçbir şey indirilmez.

## Geliştirme

```sh
cargo test                                   # birim sınamaları; komutların geçici bir uygulamadaki sınaması
KOMPOZR_SOURCE=/yol/KompozR cargo test       # KompozR checkout'u isteyen sınamalar bunu kullanır
KOMPOZ_NEW_APP_TEST=1 KOMPOZR_SOURCE=… cargo test -p kompoz-tool --test new_app   # yeni uygulamaları derler, çalıştırır
```

`KOMPOZR_SOURCE` verilmezse sınamalar, bu deponun yanındaki KompozR checkout'unu (`../KompozR`) kullanır. O da
yoksa checkout isteyen sınamalar atlanır.

KompozR'ın kendi `cargo xtask new | package | dev | check | preview | web | windows-dist` komutları bu aracı
çalıştırır. Aracı şu sırayla arar:

1. `KOMPOZ_TOOL`
2. PATH'teki `kompoz`
3. KompozR checkout'unun yanındaki ya da `KOMPOZ_TOOL_SOURCE` ile belirtilen bu depo

KompozR'ın CI'ı aracı `xtask/kompoz-tool.toml` dosyasındaki revizyondan kurar.

## Lisans

Apache-2.0 ([LICENSE](LICENSE)).
