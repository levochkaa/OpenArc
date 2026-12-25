OpenArc 0.6.0 tar den stabila datorwebbläsaren till Windows och Linux. Mac-appen delar nu sitt gränssnitt i Rust och GPUI med båda.

## På alla datorer

- Fäll ihop ett Utrymme utan att tappa den aktuella fliken ur sikte, även i en mapp. Dra en fäst flik under ”Ny flik” för att lossa den, även när listan är tom.
- Välj ett tema under konfigurationen. Justera färgerna i samma redigerare som du sedan använder i ditt Utrymme.
- Håll pekaren över Chatt för att förhandsvisa den. Där kan du skriva, starta en konversation eller öppna en tidigare igen. Använd Cmd+B på Mac eller Ctrl+B på Windows och Linux för att hålla Chatt öppen.
- Flikar som en agent öppnar visas tillsammans i sidofältet. Den valfria assistenten använder pi 1.11.0.
- Du hittar ”Rapportera ett problem” i kommandofältet. Du väljer själv om du vill bifoga en diagnostiklogg för den aktuella sessionen. Loggen innehåller inga webbadresser.
- Vi har minskat arbetet vid flikbyten, sidofältets animationer och inaktivitet. Tilläggsbutiken nämner nu OpenArc på knapparna för att installera och ta bort.

## Mac

- Det nya gränssnittet behåller din profil, dina Utrymmen och dina flikar. Den universella versionen fungerar på Apple silicon och Intel.
- Välj i Inställningar hur skyddad video spelas upp. Det experimentella alternativet FairPlay håller kvar sidor som stöds i Chromium med dina tillägg. WebKit finns som reserv.
- Rubrikerna i tilläggens förfrågningar förblir nu synliga, och bekräftelsen stannar på skärmen.
- Utgåvor med Ladybird innehåller Ladybird 2026.51.1.

## Windows

- Det finns separata installationsprogram för x64 och Arm64.

## Linux

- OpenArc för x86_64 finns som AppImage, Debian-paket och RPM. Det har stöd för X11 och inbyggt Wayland.
- Använd `openarc serve` för att köra webbläsaren utan skärm. Från kommandoraden kan du logga in, öppna sidor och ladda ner filer.

## Flikar, sökning och synkronisering

- När synkronisering är avstängd behåller nya profiler flikarna tills du stänger dem. Befintliga intervall för automatisk arkivering förblir som du har ställt in dem.
- Egna webbplatssökningar synkroniseras mellan enheter med samma konto. Katalogen har fått arXiv, Apple Developer och Yelp.
- När du loggar in behåller du ditt befintliga Utrymme. Öppna och hopfällda mappar är likadana på alla dina enheter.

