OpenArc 0.6.1 zostawia wideo na widoku, gdy opuszczasz okno, znów uruchamia rozszerzenia Manifest V2 i pozwala wybrać edycję w systemach Windows i Linux.

## Na wszystkich komputerach

- Gdy opuścisz okno w trakcie odtwarzania wideo, przejdzie ono do obrazu w obrazie. Gdy wrócisz, wideo wróci na swoją kartę. Wyłączysz to jednym ustawieniem w sekcji „Zaawansowane”.
- Przycisk „Wróć do karty” w trybie obrazu w obrazie przenosi teraz okno OpenArc na wierzch.
- Rozszerzenia Manifest V2 nadal działają, w tym pełny uBlock Origin.
- Panele boczne rozszerzeń, które zmieniają się zależnie od karty, znów się otwierają, a wyskakujące okienka, które same się zamykają, znikają. Przypięte rozszerzenia i przyciski paska narzędzi mają ten sam kształt i podświetlenie po najechaniu.
- Agenci mogą się logować danymi z Twojego 1Password. Użycie haseł zapisanych w OpenArc potwierdzasz raz dziennie dla każdego agenta.
- Karty w tle z grafiką 3D zwalniają pamięć wideo.
- Ikony witryn zostają na pasku bocznym po zerwaniu połączenia.
- Litery z ogonkami, takie jak g i y, nie są już ucinane w etykietach i polach tekstowych.
- Sprawdziliśmy interfejs w 46 językach, poprawiliśmy błędne terminy i przetłumaczyliśmy to, co pozostało po angielsku.

## Mac

- Używaj kluczy dostępu z Pęku kluczy iCloud i 1Password w oknie Google Chrome. OpenArc najpierw proponuje własny klucz dostępu. Ustawienie jest włączone, gdy masz zainstalowaną przeglądarkę Google Chrome.
- Wersje na układ scalony Apple i na Intel pobiera się teraz osobno, a każda jest mniej więcej o połowę mniejsza. Uniwersalny obraz dysku jest nadal dostępny, a aktualizacje dobierają właściwą wersję do Twojego Maca.
- Instalacja przez Homebrew: `brew install levochkaa/tap/openarc`.

## Windows i Linux

- Wybierz edycję w sekcji Ustawienia ▸ Ogólne. Domyślna zawiera tylko silnik Chrome i jest mniejsza do pobrania. Pełna dodaje Ladybird. Dwie kolejne edycje zawierają sam Ladybird albo tylko systemowy widok internetowy.
- Instalacje w systemie Windows i z AppImage sprzed tej wersji pozostają przy edycji pełnej. Pakiet `openarc` dla apt i dnf nie zawiera już Ladybird: aby go zachować, zainstaluj `openarc-full`.

## Linux

- W systemie Linux możesz też zainstalować OpenArc przez Flatpak, Nix lub Arch PKGBUILD.
- W systemie Linux import znajduje nowsze foldery profili Firefox i LibreWolf.
