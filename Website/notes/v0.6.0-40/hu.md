Az OpenArc 0.6.0 elhozza a stabil asztali böngészőt Windowsra és Linuxra. A Mac-alkalmazás mostantól ugyanazt a Rust- és GPUI-alapú felületet használja, mint ezek.

## Minden számítógépen

- Csukjon össze egy teret úgy, hogy az aktuális lap szem előtt marad, akkor is, ha mappában van. Egy rögzített lap rögzítésének feloldásához húzza azt az „Új lap” alá, akár üres listánál is.
- Válasszon témát már a beállításkor. A színeket ugyanabban a szerkesztőben módosíthatja, amelyet később a terében is használ.
- Vigye a mutatót a Csevegés fölé az előnézethez. Az előnézetben írhat, új beszélgetést kezdhet, vagy megnyithat egy korábbit. A Csevegés nyitva marad, ha Macen a Cmd+B, Windowson és Linuxon a Ctrl+B billentyűket nyomja le.
- Az ügynök által megnyitott lapok együtt jelennek meg az oldalsávon. A választható asszisztens a pi 1.11.0 verzióját használja.
- A „Probléma bejelentése” a parancssávon érhető el. Ön dönti el, hogy csatolja-e az aktuális munkamenet diagnosztikai naplóját. A napló nem tartalmaz webcímeket.
- Csökkentettük a terhelést lapváltáskor, az oldalsáv animációi közben és tétlenségkor. A bővítményáruház telepítő és eltávolító gombjain mostantól az OpenArc neve szerepel.

## Mac

- Az új felület megőrzi a profilját, a tereit és a lapjait. Az univerzális letöltés Apple siliconon és Intelen is fut.
- A Beállításokban kiválaszthatja, hogyan játssza le a védett videókat. A kísérleti FairPlay lehetőség a támogatott oldalakat a Chromiumban tartja a bővítményeivel együtt. Tartalék megoldásként a WebKit is elérhető.
- A bővítmények kéréseinek címsora mostantól látható marad, a megerősítés pedig a képernyőn marad.
- A Ladybirdöt tartalmazó kiadásokban a Ladybird 2026.51.1 található.

## Windows

- Külön telepítő van x64 és Arm64 rendszerre.

## Linux

- Az OpenArc x86_64 rendszerre AppImage, Debian-csomag és RPM formában érhető el. Támogatja az X11-et és a natív Waylandet.
- Az `openarc serve` paranccsal képernyő nélkül futtathatja a böngészőt. A parancssorból bejelentkezhet, oldalakat nyithat meg és fájlokat tölthet le.

## Lapok, keresés és szinkronizálás

- Kikapcsolt szinkronizálásnál az új profilok megtartják a lapokat, amíg be nem zárja őket. Az automatikus archiválás meglévő időközei úgy maradnak, ahogy beállította őket.
- Az egyéni webhelykeresések szinkronizálódnak az azonos fiókot használó eszközök között. A katalógusba bekerült az arXiv, az Apple Developer és a Yelp.
- Bejelentkezéskor megmarad a meglévő tere. A nyitott és összecsukott mappák minden eszközén ugyanolyanok.

