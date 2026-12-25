OpenArc 0.6.1 holder videoen synlig når du forlater vinduet, kjører Manifest V2-utvidelser igjen og lar deg velge utgave på Windows og Linux.

## På alle datamaskiner

- Forlat vinduet mens en video spilles av, så flyttes den til «Bilde i bilde». Kom tilbake, så går den tilbake til fanen sin. Én innstilling under «Avansert» slår dette av.
- «Tilbake til fanen» i «Bilde i bilde» legger nå OpenArc-vinduet fremst.
- Manifest V2-utvidelser fortsetter å virke, også fullversjonen av uBlock Origin.
- Sidepaneler fra utvidelser som endrer seg fra fane til fane, kan åpnes igjen, og popup-vinduer som lukker seg selv, forsvinner. Festede utvidelser og knapper på verktøylinjen har nå samme form og samme effekt når du peker på dem.
- Agenter kan logge på med påloggingene dine fra 1Password. For passord som er lagret i OpenArc, bekrefter du én gang om dagen for hver agent.
- Bakgrunnsfaner med 3D-grafikk frigir videominnet sitt igjen.
- Nettstedsikoner blir værende i sidefeltet etter at tilkoblingen har falt ut.
- Bokstaver med underlengde, for eksempel g og y, blir ikke lenger kuttet i etiketter og tekstfelt.
- Vi har gått gjennom grensesnittet på 46 språk, rettet feil ord og oversatt det som fortsatt sto på engelsk.

## Mac

- Bruk tilgangsnøkler fra iCloud-nøkkelring og 1Password via vinduet til Google Chrome. OpenArc tilbyr sin egen tilgangsnøkkel først. Innstillingen er på når Google Chrome er installert.
- Apple-chip og Intel har nå hver sin nedlasting, omtrent halvparten så stor. Et universelt diskbilde er fortsatt tilgjengelig, og oppdateringer velger riktig versjon for Macen din.
- Installer med Homebrew: `brew install levochkaa/tap/openarc`.

## Windows og Linux

- Velg utgave i «Innstillinger» ▸ «Generelt». Standardutgaven har bare Chromes motor og er mindre å laste ned. «Full» legger til Ladybird. To andre utgaver har bare Ladybird eller bare systemets nettvisning.
- Windows- og AppImage-installasjoner fra før denne versjonen blir værende på «Full». Pakken `openarc` for apt og dnf inneholder ikke lenger Ladybird: installer `openarc-full` for å beholde den.

## Linux

- På Linux kan du også installere OpenArc med Flatpak, Nix eller Arch PKGBUILD.
- Importen finner de nyere profilmappene til Firefox og LibreWolf på Linux.
