OpenArc 0.6.0 wprowadza stabilną przeglądarkę na komputery do systemów Windows i Linux. Aplikacja na Maca ma teraz wspólny z nimi interfejs oparty na Rust i GPUI.

## Na wszystkich komputerach

- Zwiń Przestrzeń i nie trać z oczu bieżącej karty, nawet gdy jest w folderze. Aby odpiąć kartę, przeciągnij ją pod „Nowa karta”, także gdy lista jest pusta.
- Wybierz motyw podczas konfiguracji. Kolory dostosujesz w tym samym edytorze, którego później używasz w swojej Przestrzeni.
- Najedź wskaźnikiem, aby zobaczyć podgląd Czatu. W podglądzie możesz pisać, zacząć rozmowę lub wrócić do wcześniejszej. Skrót Cmd+B na Macu albo Ctrl+B w systemach Windows i Linux pozostawia Czat otwarty.
- Karty otwarte przez agenta są widoczne razem na pasku bocznym. Opcjonalny asystent używa pi 1.11.0.
- Opcję „Zgłoś problem” znajdziesz na pasku poleceń. Możesz dołączyć dziennik diagnostyczny bieżącej sesji, ale nie musisz. Dziennik nie zawiera adresów stron.
- Ograniczyliśmy obciążenie przy przełączaniu kart, animacjach paska bocznego i w bezczynności. Sklep z rozszerzeniami podaje teraz nazwę OpenArc na przyciskach instalacji i usuwania.

## Mac

- Nowy interfejs zachowuje Twój profil, Przestrzenie i karty. Wersja uniwersalna działa na Apple silicon i procesorach Intel.
- W Ustawieniach wybierz sposób odtwarzania chronionych filmów. Eksperymentalna opcja FairPlay pozostawia obsługiwane strony w Chromium razem z Twoimi rozszerzeniami. Jako rozwiązanie zapasowe jest dostępny WebKit.
- Nagłówki próśb rozszerzeń są teraz zawsze widoczne, a potwierdzenie pozostaje na ekranie.
- Edycje z Ladybird zawierają Ladybird 2026.51.1.

## Windows

- Dostępne są osobne instalatory dla x64 i Arm64.

## Linux

- OpenArc dla x86_64 jest dostępny jako AppImage, pakiet Debian i RPM. Obsługuje X11 i natywny Wayland.
- Polecenie `openarc serve` uruchamia przeglądarkę bez ekranu. Z wiersza poleceń możesz się zalogować, otwierać strony i pobierać pliki.

## Karty, wyszukiwanie i synchronizacja

- Przy wyłączonej synchronizacji nowe profile przechowują karty, dopóki ich nie zamkniesz. Dotychczasowe okresy automatycznej archiwizacji pozostają bez zmian.
- Własne wyszukiwania w witrynach synchronizują się między urządzeniami na tym samym koncie. Do katalogu dodaliśmy arXiv, Apple Developer i Yelp.
- Po zalogowaniu Twoja dotychczasowa Przestrzeń zostaje. Rozwinięte i zwinięte foldery są takie same na wszystkich urządzeniach.

