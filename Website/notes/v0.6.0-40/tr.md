OpenArc 0.6.0, kararlı masaüstü tarayıcısını Windows ve Linux’a getiriyor. Mac uygulaması artık ikisiyle aynı Rust ve GPUI arayüzünü paylaşıyor.

## Tüm masaüstü sistemlerinde

- Bir Alanı daralttığınızda geçerli sekmeniz, bir klasörün içinde olsa bile gözünüzün önünde kalıyor. Sabitlenmiş bir sekmenin sabitlemesini kaldırmak için onu Yeni Sekme’nin altına sürükleyin; liste boşken de olur.
- Kurulum sırasında bir tema seçin. Renkleri, daha sonra Alanınızda kullanacağınız düzenleyicide ayarlayın.
- Sohbet’i önizlemek için işaretçiyi üzerine getirin. Önizlemede yazabilir, bir konuşma başlatabilir veya eskisini yeniden açabilirsiniz. Sohbet’i açık tutmak için Mac’te Cmd+B, Windows ve Linux’ta Ctrl+B tuşlarını kullanın.
- Bir ajanın açtığı sekmeler kenar çubuğunda bir arada görünüyor. İsteğe bağlı asistan pi 1.11.0 kullanıyor.
- Sorun Bildir’i komut çubuğunda bulabilirsiniz. Geçerli oturumun tanılama günlüğünü ekleyip eklememeyi siz seçersiniz. Günlükte web adresleri yer almaz.
- Sekme değiştirirken, kenar çubuğu animasyonlarında ve boştayken yapılan işi azalttık. Uzantı mağazası artık yükleme ve kaldırma düğmelerinde OpenArc adını gösteriyor.

## Mac

- Yeni arayüz profilinizi, Alanlarınızı ve sekmelerinizi koruyor. Evrensel indirme, Apple silicon ve Intel’de çalışıyor.
- Korumalı videonun nasıl oynatılacağını Ayarlar’dan seçin. Deneysel FairPlay seçeneği, desteklenen sayfaları uzantılarınızla birlikte Chromium’da tutuyor. Yedek olarak WebKit kullanılabilir.
- Uzantı isteklerinin başlıkları artık görünür kalıyor ve onay ekranda duruyor.
- Ladybird içeren sürümlerde Ladybird 2026.51.1 var.

## Windows

- x64 ve Arm64 için ayrı yükleyiciler var.

## Linux

- x86_64 için OpenArc; AppImage, Debian paketi ve RPM olarak sunuluyor. X11’i ve yerel Wayland’i destekliyor.
- Tarayıcıyı ekran olmadan çalıştırmak için `openarc serve` kullanın. Komut satırından oturum açabilir, sayfa açabilir ve dosya indirebilirsiniz.

## Sekmeler, arama ve eşzamanlama

- Eşzamanlama kapalıyken yeni profiller, siz kapatana kadar sekmeleri tutuyor. Mevcut otomatik arşivleme aralıkları ayarladığınız gibi kalıyor.
- Özel site aramaları aynı hesaptaki aygıtlar arasında eşzamanlanıyor. Kataloğa arXiv, Apple Developer ve Yelp eklendi.
- Oturum açtığınızda mevcut Alanınız korunuyor. Açık ve daraltılmış klasörler tüm aygıtlarınızda aynı kalıyor.

