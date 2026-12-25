OpenArc 0.6.1 houdt je video in beeld als je het venster verlaat, laat Manifest V2-extensies weer werken en laat je op Windows en Linux een editie kiezen.

## Op alle desktopsystemen

- Verlaat je het venster terwijl er een video speelt, dan gaat die naar ‘Beeld in beeld’. Kom je terug, dan keert de video terug naar zijn tabblad. Met één instelling onder ‘Geavanceerd’ zet je dit uit.
- ‘Terug naar tabblad’ in ‘Beeld in beeld’ haalt het OpenArc-venster nu naar voren.
- Manifest V2-extensies blijven werken, ook de volledige uBlock Origin.
- Zijpanelen van extensies die per tabblad verschillen gaan weer open, en pop-ups die zichzelf sluiten verdwijnen ook echt. Vastgezette extensies en knoppen in de werkbalk hebben nu dezelfde vorm en hetzelfde hovereffect.
- Agenten kunnen inloggen met de logins uit je 1Password. Voor wachtwoorden die in OpenArc zijn opgeslagen, geef je per agent één keer per dag toestemming.
- Achtergrondtabbladen met 3D-beelden geven hun videogeheugen weer vrij.
- Sitepictogrammen blijven in de zijbalk staan nadat de verbinding is weggevallen.
- Letters met een staart, zoals g en y, worden niet meer afgesneden in labels en tekstvelden.
- We hebben de interface in 46 talen nagekeken, verkeerde termen verbeterd en vertaald wat nog in het Engels stond.

## Mac

- Gebruik toegangssleutels uit iCloud-sleutelhanger en 1Password via het venster van Google Chrome. OpenArc biedt eerst zijn eigen toegangssleutel aan. De instelling staat aan als Google Chrome is geïnstalleerd.
- Apple silicon en Intel hebben nu aparte downloads, elk ongeveer half zo groot. Er is nog steeds een universele schijfkopie, en updates kiezen de juiste versie voor je Mac.
- Installeer met Homebrew: `brew install levochkaa/tap/openarc`.

## Windows en Linux

- Kies een editie in ‘Instellingen’ ▸ ‘Algemeen’. De standaardeditie heeft alleen de Chrome-engine en is een kleinere download. ‘Volledig’ voegt Ladybird toe. Twee andere edities bevatten alleen Ladybird of alleen de webweergave van het systeem.
- Windows- en AppImage-installaties van vóór deze versie blijven op ‘Volledig’. Het pakket `openarc` voor apt en dnf bevat Ladybird niet meer: installeer `openarc-full` om het te behouden.

## Linux

- Op Linux kun je OpenArc ook installeren met Flatpak, Nix of de Arch PKGBUILD.
- De import vindt op Linux de nieuwere profielmappen van Firefox en LibreWolf.
