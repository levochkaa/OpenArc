OpenArc 0.6.1 håller videon synlig när du lämnar fönstret, kör Manifest V2-tillägg igen och låter dig välja utgåva på Windows och Linux.

## På alla datorer

- Lämna fönstret medan en video spelas så flyttas den till ”Bild i bild”. Kom tillbaka så återgår den till sin flik. En inställning under ”Avancerat” stänger av det här.
- ”Tillbaka till fliken” i ”Bild i bild” lägger nu OpenArc-fönstret överst.
- Manifest V2-tillägg fortsätter att fungera, även fullständiga uBlock Origin.
- Tilläggens sidopaneler som ändras från flik till flik går att öppna igen, och popupfönster som stänger sig själva försvinner. Fästa tillägg och knappar i verktygsfältet har nu samma form och samma effekt när du pekar på dem.
- Agenter kan logga in med dina inloggningar från 1Password. För lösenord som sparats i OpenArc bekräftar du en gång om dagen för varje agent.
- Bakgrundsflikar med 3D-grafik frigör sitt videominne.
- Webbplatsikoner finns kvar i sidofältet efter ett anslutningsavbrott.
- Bokstäver med nedstaplar, till exempel g och y, kapas inte längre i etiketter och textfält.
- Vi har gått igenom gränssnittet på 46 språk, rättat felaktiga termer och översatt det som fortfarande var på engelska.

## Mac

- Använd lösennycklar från iCloud-nyckelring och 1Password via Google Chromes fönster. OpenArc erbjuder sin egen lösennyckel först. Inställningen är på när Google Chrome är installerat.
- Apple-chip och Intel har nu separata nedladdningar, var och en ungefär hälften så stor. En universell diskbild finns fortfarande, och uppdateringar väljer rätt version för din Mac.
- Installera med Homebrew: `brew install levochkaa/tap/openarc`.

## Windows och Linux

- Välj utgåva i ”Inställningar” ▸ ”Allmänt”. Standardutgåvan har bara Chromes motor och är mindre att ladda ner. ”Full” lägger till Ladybird. Ytterligare två utgåvor har bara Ladybird eller bara systemets webbvy.
- Windows- och AppImage-installationer från före den här versionen stannar på ”Full”. Paketet `openarc` för apt och dnf innehåller inte längre Ladybird: installera `openarc-full` för att behålla det.

## Linux

- På Linux kan du även installera OpenArc med Flatpak, Nix eller Arch PKGBUILD.
- Importen hittar de nyare profilmapparna för Firefox och LibreWolf på Linux.
