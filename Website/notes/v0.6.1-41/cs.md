OpenArc 0.6.1 nechává video na očích, když opustíte okno, znovu spouští rozšíření Manifest V2 a ve Windows a Linuxu umožňuje vybrat edici.

## Na všech počítačích

- Když opustíte okno během přehrávání videa, video se přesune do obrazu v obraze. Po návratu se vrátí na svou kartu. Vypnete to jediným nastavením v části „Pokročilé“.
- Tlačítko „Zpět na kartu“ v režimu obraz v obraze teď přenese okno OpenArc do popředí.
- Rozšíření Manifest V2 fungují dál, včetně plného uBlock Origin.
- Boční panely rozšíření, které se mění podle karty, se znovu otevírají a vyskakovací okna, která se sama zavírají, zmizí. Připnutá rozšíření a tlačítka na panelu nástrojů mají stejný tvar i zvýraznění po najetí myší.
- Agenti se mohou přihlašovat údaji z vašeho 1Password. Použití hesel uložených v OpenArc potvrzujete jednou denně pro každého agenta.
- Karty na pozadí s 3D grafikou uvolňují grafickou paměť.
- Ikony webů zůstávají v postranním panelu i po výpadku připojení.
- Písmena s ocásky, jako g a y, už nejsou v popiscích a textových polích oříznutá.
- Prošli jsme rozhraní ve 46 jazycích, opravili chybné termíny a přeložili, co zůstalo v angličtině.

## Mac

- Používejte přístupové klíče z Klíčenky na iCloudu a z 1Password přes okno Google Chrome. OpenArc nejdřív nabídne vlastní přístupový klíč. Nastavení je zapnuté, když máte nainstalovaný Google Chrome.
- Verze pro čip Apple a pro Intel se teď stahují zvlášť a každá má zhruba poloviční velikost. Univerzální obraz disku je stále k dispozici a aktualizace vyberou správné sestavení pro váš Mac.
- Instalace přes Homebrew: `brew install levochkaa/tap/openarc`.

## Windows a Linux

- Edici si vyberte v části Nastavení ▸ Obecné. Výchozí má jen jádro Chrome a stahuje se u ní méně dat. Plná přidává Ladybird. Další dvě edice obsahují samotný Ladybird, nebo jen systémové webové zobrazení.
- Instalace ve Windows a z AppImage z doby před touto verzí zůstávají u plné edice. Balíček `openarc` pro apt a dnf už Ladybird neobsahuje: pokud si ho chcete nechat, nainstalujte `openarc-full`.

## Linux

- V Linuxu můžete OpenArc nainstalovat také přes Flatpak, Nix nebo Arch PKGBUILD.
- Import v Linuxu najde novější složky profilů Firefox a LibreWolf.
