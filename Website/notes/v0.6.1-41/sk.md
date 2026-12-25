OpenArc 0.6.1 necháva video na očiach, keď opustíte okno, znova spúšťa rozšírenia Manifest V2 a vo Windows a Linuxe umožňuje vybrať edíciu.

## Na všetkých počítačoch

- Keď opustíte okno počas prehrávania videa, video sa presunie do obrazu v obraze. Po návrate sa vráti na svoju kartu. Vypnete to jediným nastavením v časti „Pokročilé“.
- Tlačidlo „Späť na kartu“ v režime obraz v obraze teraz prenesie okno OpenArc do popredia.
- Rozšírenia Manifest V2 fungujú naďalej vrátane plného uBlock Origin.
- Bočné panely rozšírení, ktoré sa menia podľa karty, sa znova otvárajú a vyskakovacie okná, ktoré sa samy zatvárajú, zmiznú. Pripnuté rozšírenia a tlačidlá na paneli s nástrojmi majú rovnaký tvar aj zvýraznenie po prejdení myšou.
- Agenti sa môžu prihlasovať údajmi z vášho 1Password. Použitie hesiel uložených v OpenArc potvrdzujete raz denne pre každého agenta.
- Karty na pozadí s 3D grafikou uvoľňujú grafickú pamäť.
- Ikony webov zostávajú na bočnom paneli aj po výpadku pripojenia.
- Písmená s chvostíkmi, ako g a y, už nie sú v popisoch a textových poliach orezané.
- Prešli sme rozhranie v 46 jazykoch, opravili nesprávne termíny a preložili, čo zostalo v angličtine.

## Mac

- Používajte prístupové kľúče z iCloud Kľúčenky a z 1Password cez okno Google Chrome. OpenArc najprv ponúkne vlastný prístupový kľúč. Nastavenie je zapnuté, keď máte nainštalovaný Google Chrome.
- Verzie pre čip Apple a pre Intel sa teraz sťahujú osobitne a každá má približne polovičnú veľkosť. Univerzálny obraz disku je stále k dispozícii a aktualizácie vyberú správne zostavenie pre váš Mac.
- Inštalácia cez Homebrew: `brew install levochkaa/tap/openarc`.

## Windows a Linux

- Edíciu si vyberte v časti Nastavenia ▸ Všeobecné. Predvolená má iba jadro Chrome a sťahuje sa pri nej menej dát. Plná pridáva Ladybird. Ďalšie dve edície obsahujú samotný Ladybird alebo iba systémové webové zobrazenie.
- Inštalácie vo Windows a z AppImage spred tejto verzie zostávajú pri plnej edícii. Balík `openarc` pre apt a dnf už Ladybird neobsahuje: ak si ho chcete ponechať, nainštalujte `openarc-full`.

## Linux

- V Linuxe môžete OpenArc nainštalovať aj cez Flatpak, Nix alebo Arch PKGBUILD.
- Import v Linuxe nájde novšie priečinky profilov Firefox a LibreWolf.
