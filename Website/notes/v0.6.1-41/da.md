OpenArc 0.6.1 holder din video synlig, når du forlader vinduet, kører Manifest V2-udvidelser igen og lader dig vælge en udgave på Windows og Linux.

## På alle computere

- Når du forlader vinduet, mens en video afspilles, flytter den til “Billede i billede”. Når du kommer tilbage, vender den tilbage til sin fane. En enkelt indstilling under “Avanceret” slår det fra.
- “Tilbage til fane” i “Billede i billede” lægger nu OpenArc-vinduet forrest.
- Manifest V2-udvidelser bliver ved med at virke, også den fulde uBlock Origin.
- Udvidelsers sidepaneler, der skifter fra fane til fane, kan åbnes igen, og pop op-vinduer, der lukker sig selv, forsvinder. Fastgjorte udvidelser og knapper på værktøjslinjen har nu samme form og samme effekt, når du peger på dem.
- Agenter kan logge ind med dine logins fra 1Password. For adgangskoder, der er gemt i OpenArc, bekræfter du én gang om dagen for hver agent.
- Baggrundsfaner med 3D-grafik frigiver deres videohukommelse igen.
- Webstedsikoner bliver i sidebjælken, når forbindelsen har været afbrudt.
- Bogstaver med underlængder, f.eks. g og y, bliver ikke længere skåret af i etiketter og tekstfelter.
- Vi har gennemgået brugerfladen på 46 sprog, rettet forkerte ord og oversat det, der stadig stod på engelsk.

## Mac

- Brug adgangsnøgler fra iCloud-nøglering og 1Password via Google Chromes vindue. OpenArc tilbyder sin egen adgangsnøgle først. Indstillingen er slået til, når Google Chrome er installeret.
- Apple Silicon og Intel har nu hver sin download, der er cirka halvt så stor. Der findes stadig et universelt diskbillede, og opdateringer vælger den rigtige version til din Mac.
- Installer med Homebrew: `brew install levochkaa/tap/openarc`.

## Windows og Linux

- Vælg en udgave i “Indstillinger” ▸ “Generelt”. Standardudgaven har kun Chromes motor og er mindre at hente. “Fuld” tilføjer Ladybird. To andre udgaver har kun Ladybird eller kun systemets webvisning.
- Windows- og AppImage-installationer fra før denne version bliver på “Fuld”. Pakken `openarc` til apt og dnf indeholder ikke længere Ladybird: installer `openarc-full` for at beholde den.

## Linux

- På Linux kan du også installere OpenArc med Flatpak, Nix eller Arch PKGBUILD.
- Importen finder de nyere profilmapper fra Firefox og LibreWolf på Linux.
