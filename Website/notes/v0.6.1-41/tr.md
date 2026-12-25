OpenArc 0.6.1, pencereden ayrıldığınızda videonuzu göz önünde tutar, Manifest V2 uzantılarını yeniden çalıştırır ve Windows ile Linux’ta sürüm seçmenizi sağlar.

## Tüm masaüstü sistemlerinde

- Video oynarken pencereden ayrılırsanız video Resim İçinde Resim’e geçer. Geri geldiğinizde sekmesine döner. Gelişmiş altındaki tek bir ayar bunu kapatır.
- Resim İçinde Resim’deki “Sekmeye Geri Dön” artık OpenArc penceresini öne getiriyor.
- Manifest V2 uzantıları, tam uBlock Origin dahil, çalışmaya devam ediyor.
- Sekmeden sekmeye değişen uzantı yan panelleri yeniden açılıyor, kendini kapatan açılır pencereler de ekrandan kalkıyor. Sabitlenmiş uzantılar ile araç çubuğu düğmelerinin şekli ve üzerine gelme efekti artık aynı.
- Ajanlar 1Password’ünüzdeki giriş bilgileriyle oturum açabilir. OpenArc’ta kayıtlı şifreler için her ajana günde bir kez onay verirsiniz.
- 3D grafik içeren arka plan sekmeleri, kullandıkları video belleğini serbest bırakıyor.
- Site simgeleri, bağlantı koptuktan sonra da kenar çubuğunda kalıyor.
- g ve y gibi kuyruklu harfler artık etiketlerde ve metin alanlarında kesilmiyor.
- Arayüzü 46 dilde gözden geçirdik, yanlış terimleri düzelttik ve İngilizce kalan yerleri çevirdik.

## Mac

- iCloud Anahtar Zinciri’ndeki ve 1Password’deki geçiş anahtarlarını Google Chrome penceresi üzerinden kullanın. OpenArc önce kendi geçiş anahtarını önerir. Google Chrome yüklüyse bu ayar açıktır.
- Apple silicon ve Intel için artık ayrı indirmeler var; her biri yaklaşık yarı boyutta. Evrensel disk görüntüsü hâlâ sunuluyor ve güncellemeler Mac’iniz için doğru olanı seçiyor.
- Homebrew ile yükleyin: `brew install levochkaa/tap/openarc`.

## Windows ve Linux

- Ayarlar ▸ Genel’de bir sürüm seçin. Varsayılan sürümde yalnızca Chrome motoru bulunur ve indirme boyutu daha küçüktür. Tam sürüm Ladybird’ü ekler. İki sürüm daha var: birinde yalnızca Ladybird, diğerinde yalnızca sistemin web görünümü bulunur.
- Bu güncellemeden önceki Windows ve AppImage kurulumları Tam sürümde kalır. apt ve dnf için `openarc` paketi artık Ladybird’ü içermiyor: Ladybird’ün kalması için `openarc-full` paketini yükleyin.

## Linux

- Linux’ta OpenArc’ı Flatpak, Nix veya Arch PKGBUILD ile de yükleyebilirsiniz.
- İçe aktarma, Linux’ta Firefox ve LibreWolf’un daha yeni profil klasörlerini buluyor.
