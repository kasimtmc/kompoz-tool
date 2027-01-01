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
  uygulamaya, hedef klasöründe bir Gradle projesi üretilir. Yaptıklarının `SHA256SUMS` dosyasını da yazar,
  `KOMPOZ_SIGNING_KEY` ile imzalar (bkz. *İmzalı sürümler*).
- **`kompoz release sign <klasör>`**: `<klasör>`deki her dosya için `SHA256SUMS` yazar ve onu `KOMPOZ_SIGNING_KEY`
  ile `SHA256SUMS.sig` olarak imzalar. Uygulamanın manifestinde `updates.public_key` varsa anahtar olmadan hata
  verir. Paketleri birkaç işte yapılan bir sürümde, toplanan dosyalar üzerinde sürüm işinde çalıştırılır.
- **`kompoz release verify <klasör> [--public-key <anahtar | dosya.pub>]`**: Sürümü uygulamanın güncelleyicisi gibi
  denetler: önce `SHA256SUMS` üzerindeki imzayı (`--public-key` ile, verilmezse uygulamanın `updates.public_key`'i
  ile), sonra her dosyanın SHA-256'sını ve her dosyanın listede olduğunu.
- **`kompoz keys generate <dosya>`**: signify biçiminde bir imza anahtarı çifti oluşturur: gizli anahtar `<dosya>`ya
  (kip 0600, var olan bir dosyanın üzerine asla yazılmaz), açık anahtar yanına (`.pub`); manifest için `public_key`
  satırını yazdırır.
- **`kompoz index check [<kotlin.txt | crate klasörü>]`**: Bir kütüphanenin dağıttığı Kotlin dizin parçasını,
  Cargo.toml'unun yanındaki `kompoz-index/kotlin.txt` dosyasını (bkz. KompozR'ın
  [kütüphaneler](https://github.com/kasimtmc/KompozR/blob/main/docs/reference/tr/libraries.md) sayfası), KompozR'ın
  CI'ı kendi parçalarını nasıl denetliyorsa öyle, katı biçimde denetler:
  - biçimi ve her kaydı
  - paket kurallarını, her adın `package` ve `outside` kayıtlarını
  - parçanın `crate`'inin crate'in adı olduğunu
  - varsa `kompoz-index/docs.txt` dosyasını, parçaya göre

  Verilen, parçanın kendisi, crate'in klasörü ya da onun `kompoz-index/` klasörü olabilir; verilmezse geçerli
  klasörün crate'i denetlenir. Her sorun `<dosya>:<satır>: <ileti>` olarak yazılır ve komut hata verir; sorun yoksa
  her dosya için neler içerdiğini söyleyen bir satır yazar.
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

**AppImage güncellemeleri.** AppImage'ını GitHub'ın sürümlerinde yayımlayan bir uygulama, sonraki sürümlerinin
nerede olduğunu manifestinde, AppImage belirtiminin güncelleme bilgisiyle söyler:

```toml
[package.metadata.kompoz.linux]
appimage_update = "gh-releases-zsync|owner|repo|latest|my-app-*-linux-x86_64.AppImage.zsync"
```

`kompoz package linux` bunu AppImage'a gömer (`.upd_info` bölümü) ve yanına
`<paket>-<sürüm>-linux-<mimari>.AppImage.zsync` dosyasını yazar (appimagetool'un kendi zsyncmake'i: ayrıca bir şey
kurmak gerekmez). İkisini de sürümde yayımlayın: AppImageUpdate ve AppImage başlatıcıları uygulamayı yalnızca
değişen bloklarla günceller. `zsync|<URL>` ve `pling-v1-zsync|<kimlik>|<dosya>` biçimleri de alınır; başka bir
değer manifest okunurken reddedilir, bu AppImage'ın `.zsync` dosyasına uymayan bir dosya kalıbı (başka bir
mimarininki) da daha hiçbir şey derlenmeden. Paketlemeden sonra bölüm geri okunur ve manifestteki değer olmalıdır;
`.zsync` de bu AppImage'ın olmalıdır (adı, uzunluğu ve `--check` ile SHA-1'i).

Manifestte `appimage_update` yoksa ama `[package.metadata.kompoz.updates] github = "owner/repo"` (uygulamanın
kendini güncellediği sürümler) varsa güncelleme bilgisi ondan türetilir:
`gh-releases-zsync|owner|repo|latest|<paket>-*-linux-<mimari>.AppImage.zsync` (`prereleases = true` ile
`latest-all`).

**İmzalı sürümler.** KompozR'ın güncelleyici kütüphanesi bir sürümün dosyasını ancak `SHA256SUMS` onu doğru
SHA-256'sıyla listeliyorsa kurar; uygulamanın manifestinde bir açık anahtar varsa ayrıca `SHA256SUMS.sig` (OpenBSD
signify'ın Ed25519 imzası) o anahtarla doğrulanmalıdır:

```toml
[package.metadata.kompoz.updates]
github = "owner/repo"
public_key = "RWQ…"   # `kompoz keys generate`'in ya da signify'ın kendisinin (`signify -G -n`)
```

- Anahtar çiftini `kompoz keys generate release.sec` oluşturur. `release.sec` depoya girmez: CI onun metnini bir
  gizli değişkende tutar ve araca `KOMPOZ_SIGNING_KEY` olarak verir (dosyanın metni ya da base64 satırı).
- `kompoz package`, çıktı klasörüne `SHA256SUMS` yazar ve klasördekiyle birleştirir: yaptığı dosyaların satırları
  değiştirilir ya da eklenir, öteki satırlar dosyaları durdukça kalır; böylece aynı klasöre yapılan birkaç çalıştırma
  tek bir liste olur. `KOMPOZ_SIGNING_KEY` tanımlıysa listeyi imzalar da. Anahtarın açık yarısı manifestteki
  `public_key` olmalıdır; manifestinde anahtar olmayan bir uygulama için anahtar verilmesi hatadır (güncelleyicisi
  imzayı hiç denetlemezdi). Manifestte anahtar var ama gizli anahtar yoksa liste imzasız yazılır ve güncelleyicinin
  sürümü reddedeceği uyarısı verilir.
- `kompoz release sign dist` aynısını toplanan dosyaların bütün klasörü için yapar, `kompoz release verify dist`
  sonucu denetler. İmzayı `signify -V -p release.pub -m SHA256SUMS` de denetler.

.tar.gz ayrıca kurduklarını `lib/<paket>/kompoz-installed-files.txt` dosyasında listeler (önekten göreli her dosya
ve bağlantı): güncelleyici tar kurulumunu buna göre değiştirir, eski sürümde olup yenisinde olmayanları siler.
`--check` listeyi sistemin tar'ının açtıklarıyla karşılaştırır.

**Ayrıcalıklı yardımcılar ve D-Bus hizmetleri (KompozR 0.7.0, aşama 21).** Manifestteki
`[[package.metadata.kompoz.linux.privileged_helpers]]` (her biri bir `name`, bir `message`, bir `allow`) ve
`[package.metadata.kompoz.linux] dbus_services` Linux paketlerine girer:

| Paket | Ayrıcalıklı yardımcılar | D-Bus hizmet dosyaları |
|---|---|---|
| .deb, .rpm | `/usr/libexec/<kimlik>/<ad>` (0755) ve tek bir polkit ilkesi, `/usr/share/polkit-1/actions/<kimlik>.policy`: her biri için bir `<kimlik>.<ad>` eylemi (kompoz-api-index'in `App::polkit_policy` işlevi), pkexec o programı çalıştırır; uygulamanın kimlik doğrulama istemi varsa onun eylemi de | her ad için `/usr/share/dbus-1/services/<kimlik>.<son parça>.service` (`manifest::dbus_service_file`), `Exec=/usr/bin/<program>` |
| AUR | `/usr/lib/<kimlik>/<ad>` (Arch'ta libexec yoktur: namcap oradaki bir programı reddeder), ilke onu orada adlandırır | .deb'inkiler gibi |
| .tar.gz | `libexec/<kimlik>/<ad>`, ilke `/usr/local` için yapılır (README'si: herkes için kurun, sonra ilkeyi `/usr/share/polkit-1/actions` içine kopyalayın) | `/usr/local` için yapılır (README'deki `sed` satırı onları `~/.local`'a yöneltir) |
| Flatpak | yok: korumalı alanda hiçbir şey root olarak çalışmaz (yapılırken söylenir) | kendi kimliğinin bir adı (`<kimlik>.<tek parça>`) dışa aktarılır (flatpak onun için uygulamayı çalıştırır); başka her ad çalışırken sahiplenilir (`--own-name`), onun için hiç başlatılmaz (söylenir) |
| AppImage | yok: polkit bir AppImage'ın içinden ilke okumaz, yolu bağlandıkça değişir (söylenir) | yok: veri yolunun başlatacağı sabit bir yol yok (söylenir) |

Bir yardımcı, uygulamanın paketinin o adlı programıdır (uygulama gibi derlenir, onun gibi sıyrılır), yoksa
`Cargo.toml`'un yanındaki o adlı dosyadır; ikisi de yoksa paketleme durur. Ayrıcalıklı kütüphanenin `helper_path`
işlevi onu iki yerde de bulur. Uygulama ayrıcalıklı kütüphaneyi bağladığında .deb `pkexec | policykit-1`'i, .rpm
`polkit`'i önerir, AUR paketi polkit'i isteğe bağlı sayar. Hizmet dosyalarının adı `<kimlik>.<adın son
parçası>.service`'tir (uygulamanın kendi dosyası, aynı ad için öteki uygulamalarınkinin yanında; lintian'ın
`dbus-session-service-wrong-name` bulgusu bilgi düzeyindedir).

**Flatpak'in izinleri.** Bir Flatpak pencerenin, GPU'nun ve ağın izinlerinin ötesinde bağladığı KompozR
kütüphanelerinin gerektirdiklerini ister: Secret Service (`secrets`), sistem tepsisinin D-Bus adları (`tray`),
MPRIS adı (`media-control`), feedbackd (`haptics`), her aygıt (`camera`); KompozR 0.7.0'dan beri de ses sunucusu
(`audio`, `media` ya da `mpv` ile `--socket=pulseaudio`), sistem veri yolundaki UDisks2 ve onun diskleri bağladığı
klasörler (`storage-volumes`: `--system-talk-name=org.freedesktop.UDisks2`, `--filesystem=/run/media`,
`--filesystem=/media`), dosya yöneticisinin adı (`file-manager-service`: `--own-name=org.freedesktop.FileManager1`)
ve `linux.dbus_services` adlarından kimliğinin dışında kalan her biri. Birlikte aç, duvar kâğıdı, uyanık tutma ve
simge teması portallardan geçer, bir şey istemez; ayrıcalıklı yardımcıların ve uçbirimin korumalı alanda bir
karşılığı yoktur; hiçbir izin çöp kutusunu, son dosyaları ya da küçük resimleri masaüstününkiler yapmaz (bir
Flatpak kendilerininkini `~/.var/app/<kimlik>` altında tutar: KompozR'ın sınırları).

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

Bazı kütüphaneler, platformun vermediği Rust dışı parçalara ihtiyaç duyar. Bu parçalar
[`packages/`](packages/) içindeki tariflerden bir kez derlenir (kaynaklar SHA-256 özetleriyle sabitlenmiştir,
GitHub'ın makinelerinde [`.github/workflows/packages.yml`](.github/workflows/packages.yml) derler) ve bu deponun
`packages-1` sürümünde dosya olarak yayımlanır:

| Paket | Sürüm | Hedefler | Ne için | Kendi lisansı | Boyut (.tar.gz) |
| --- | --- | --- | --- | --- | --- |
| `gstreamer-core`, `gstreamer-base`, `gstreamer-good` | 1.28.10 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `armv7-unknown-linux-gnueabihf` | `media`, `webview` | LGPL-2.1-or-later | core 1,3 / 1,2 / 1,2; base 4,7 / 4,3 / 3,8; good 6,8 / 6,5 / 5,5 MB |
| `gstreamer-bad`, `gstreamer-libav` | 1.28.10 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `armv7-unknown-linux-gnueabihf` | `webview` | LGPL-2.1-or-later | bad 3,9 / 3,2 / 3,1; libav 1,7 / 1,6 / 1,4 MB |
| `wpewebkit` | 2.54.5 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `armv7-unknown-linux-gnueabihf` | `webview` | LGPL-2.1-or-later AND BSD-2-Clause | 73,1 / 70,3 / 55,3 MB |
| `libmpv` | 0.42.0 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu`, `aarch64-pc-windows-msvc`, `aarch64-pc-windows-gnullvm` | `mpv` | LGPL-2.1-or-later (Linux), LGPL-3.0-or-later (Windows) | 15,9 / 15,0 / 54,3 / 54,3 / 38,0 / 38,0 MB |
| `libmpv-no-hevc-vvc` | 0.42.0 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | `mpv`, uygulamanın `mpv = { codecs_left_out = ["hevc", "vvc"] }` ayarı | LGPL-2.1-or-later | henüz derlenmedi |
| `lavapipe` | 26.2.4 | `x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu` | Windows'un yazılımsal Vulkan'ı | MIT AND Apache-2.0 WITH LLVM-exception AND Zlib AND BSD-3-Clause | 20,9 / 20,9 MB |
| `vulkan-loader` | 1.4.341.0 | `x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu` | Windows'un yazılımsal Vulkan'ı | Apache-2.0 | 0,3 / 0,3 MB |
| `kompozr-android-bridges` | 0.4.0 | `android` | Gradle'sız Android | Apache-2.0 | 4,8 MB |

- GStreamer paylaşılan kütüphanelerdir; GPL olan hiçbir şey yoktur (-ugly yok, x264 yok). `media` kütüphanesi core,
  base ve good'a ihtiyaç duyar (AV1, VP9, VP8, Theora, Opus, Vorbis, FLAC ve MP3'ü KompozR kendisi çözer).
  `gstreamer-bad` ayrıştırıcıları, MPEG-TS ayırıcısını, libaom'un AV1 çözücüsünü ve VA-API çözücülerini; `gstreamer-libav`
  FFmpeg'in H.264, H.265, AAC, MP3 ve AC-3 çözücülerini içerir (FFmpeg LGPL olarak, yalnızca çözücülerle derlenir ve
  eklentinin içine bağlanır: libmpv'ninkinin ya da sistemin FFmpeg'inin yerine geçebilecek ayrı FFmpeg kütüphaneleri
  yoktur).
- Boyutlar her arşivinkidir; hedeflerin sırasıyla verilmiştir.
- WPE WebKit, KompozR'ın WebView'unun kullandığı WPE Platform API'si için (libwpe ve WPEBackend-fdo olmadan),
  ortam desteği GStreamer paketleri üzerinden olacak biçimde derlenir (`<video>`, `<audio>`, Web Audio, Media Source
  Extensions; beş GStreamer paketine de bağımlıdır). Yardımcı süreçlerini kütüphanesinin yanında bulur; nereye
  açılırsa oradan çalışır.
- Linux'taki libmpv, mpv'nin GPL parçaları olmadan, FFmpeg ve libplacebo LGPL paylaşılan kütüphaneler olarak
  derlenmiş halidir. Windows'ta mpv'nin kendi LGPL derlemesidir (`libmpv-2.dll`; içindeki FFmpeg LGPL sürüm 3'tür).
- `libmpv-no-hevc-vvc`, aynı Linux derlemesidir; yalnızca FFmpeg, HEVC ve VVC olmadan yapılandırılır: ikisinin de
  ne çözücüsü ne kodlayıcısı vardır (`packages/libmpv-linux.sh --codecs-left-out hevc,vvc`:
  `--disable-decoder=hevc,hevc_*,vvc,vvc_*` ve aynısıyla `--disable-encoder=`, her kodeğin hepsi, kendisininkiler ve
  `hevc_v4l2m2m`, `hevc_vaapi` ya da `hevc_nvenc` gibi donanımınkiler; VA-API hızlandırmaları da onlarla gider, dış
  kodlayıcılar, libx265, kvazaar, VVenC, hiç etkinleştirilmez). Ayrıştırıcılar kalır: bir dosyanın HEVC izi yine
  tanınır ve bildirilir, ama hiç çözülmez. Derlemesi hem yapılandırmayı hem sonucu denetler:
  `packages/verify-codecs.sh`, libavcodec'inde `ff_hevc*_decoder`/`_encoder` ya da `ff_vvc*_decoder`/`_encoder`
  sembolü bulunmadığına bakar, onu yükleyip `avcodec_find_decoder` ile `avcodec_find_encoder`'ın iki kodek için de
  bir şey bulmadığını ve çözücü ile kodlayıcılarından hiçbirinin bu kodeklerin kimliğini taşımadığını görür
  (`packages/checks/codecs-check.c`). `verify-linux.sh` aynı denetimi başka bir sisteme kurulmuş pakette yapar.
- lavapipe, KompozR'ın CI'ının bugün gönderdiği mesa-dist-win MSVC derlemesidir. Vulkan yükleyicisi Khronos'un
  kaynağından derlenir.
- Linux paketleri, bir masaüstünde bulunmayabilecek kütüphaneleri telif dosyalarıyla birlikte
  (`share/licenses/<ad>/`) yanlarında taşır. GLib, GPU'nun ve ekranın kütüphaneleri, ses sunucularınınkiler,
  yazı tipleri ve C++ çalışma zamanı sisteme bırakılır. Her paketin `share/licenses/<ad>/` klasöründe lisans
  metinleri vardır. Bir arşivin kaydettiği lisans (`index.json` içinde ve `kompoz-package.json` dosyasında)
  taşıdığı kütüphanelerinkileri de sayar.

**HEVC ve VVC'siz libmpv.** Lisans kuralları bazı kodekleri taşımaya izin vermeyen bir uygulama (HEVC'nin ve
VVC'nin patentleri) bunu manifestinde söyler:

```toml
[package.metadata.kompoz]
mpv = { codecs_left_out = ["hevc", "vvc"] }
```

`mpv` için bir tablo, `mpv = true` gibi, uygulamanın libmpv'yi taşıdığı anlamına gelir. `codecs_left_out`,
kodekleri FFmpeg'in adlandırdığı gibi adlandırır (küçük harfler, rakamlar ve `_`); her biri bütünüyle, çözücüleri
ve kodlayıcılarıyla dışarıda bırakılır. Araç yalnızca paketi olan bir kümeyi kabul eder: bugün herhangi bir sırayla
`["hevc", "vvc"]`. Hiçbir paketin dışında bırakmadığı bir ad ya da hiçbir pakete tam uymayan bir küme, hiçbir şey
derlenmeden, sunulan kümeler söylenerek reddedilir. Ayarlandığında:

- `kompoz add`, `libmpv` yerine `libmpv-no-hevc-vvc` paketini kurar; `kompoz dev` uygulamayı onunla çalıştırır.
- `kompoz package linux`, `libmpv-no-hevc-vvc` paketini .tar.gz, AppImage ve Flatpak paketlerine koyar. Önce
  paketin libavcodec'inin iki kodeği de ne çözdüğünü ne kodladığını denetler: sembollerini ve aracın kendi mimarisi
  için kütüphaneyi yükleyerek (`avcodec_find_decoder`, `avcodec_find_encoder`, kodeklerinin kimlikleri). Paket
  kurulu değilse paketleme durur ve onu kurmayı söyler; HEVC içerebilecek sistem libmpv'si hiçbir zaman onun yerine
  konmaz.
- `kompoz licenses` onu taşındığı adıyla anar: libmpv satırı `libmpv-no-hevc-vvc, built without hevc, vvc` der.
- .deb, .rpm ve AUR paketleri yine sistemin libmpv'sine bağlanır (`libmpv2`, `libmpv.so.2`, `mpv`). Onun kodekleri
  uygulamanın değil dağıtımındır ve HEVC içerebilir.
- `kompoz package windows` libmpv taşımayı reddeder: deponun Windows libmpv'si mpv'nin kendi derlemesidir, her
  kodeğiyle. libmpv'siz bir klasör için `--no-mpv`, ya da kendi derlemeniz için `--mpv` verin; o verildiği gibi
  taşınır.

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
- `kompoz package windows`, `lavapipe`, `vulkan-loader` ve `libmpv` paketlerini buradan alır (lisans
  dosyalarıyla birlikte gönderir); `kompoz package android`, `kompozr-android-bridges` paketini alır.
  `kompoz doctor` ve `kompoz licenses` kurulu olanları bildirir.
- `kompoz package linux`, uygulamanın kütüphanelerinin ihtiyaç duyduğu Linux paketlerini (bağımlı oldukları
  paketlerle birlikte) .tar.gz, AppImage ve Flatpak paketlerine koyar: `lib/<paket>/packages/<ad>/`, lisansları
  `share/licenses/<paket>/packages/` altında; `bin/<program>` (AppImage'da AppRun) programı onlarla çalıştıran
  bir başlatıcıdır (`LD_LIBRARY_PATH`, GStreamer'ın `GST_PLUGIN_SYSTEM_PATH_1_0`, `GST_PLUGIN_SCANNER_1_0`
  değişkenleri ve uygulamaya ait bir kayıt dosyası). .deb, .rpm ve AUR paketleri bunun yerine sistemden ister.
- `kompoz dev` uygulamayı depoyu gösteren aynı değişkenlerle çalıştırır. Kurulu olmayan bir paket bildirilir ve
  sisteminki kullanılır.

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
