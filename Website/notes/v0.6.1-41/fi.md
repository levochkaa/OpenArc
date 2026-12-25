OpenArc 0.6.1 pitää videon näkyvissä, kun poistut ikkunasta, tukee taas Manifest V2 -laajennuksia ja antaa valita version Windowsissa ja Linuxissa.

## Kaikilla tietokoneilla

- Kun poistut ikkunasta videon toiston aikana, video siirtyy Kuva kuvassa -tilaan. Kun palaat, se palaa välilehteensä. Voit poistaa tämän käytöstä yhdellä asetuksella kohdassa ”Lisäasetukset”.
- Kuva kuvassa -tilan ”Takaisin välilehteen” tuo nyt OpenArcin ikkunan etualalle.
- Manifest V2 -laajennukset toimivat edelleen, myös täysi uBlock Origin.
- Laajennusten sivupaneelit, jotka muuttuvat välilehden mukaan, avautuvat taas, ja itsensä sulkevat ponnahdusikkunat katoavat näkyvistä. Kiinnitetyillä laajennuksilla ja työkalupalkin painikkeilla on nyt sama muoto ja sama korostus, kun osoitin on niiden päällä.
- Agentit voivat kirjautua sisään 1Passwordisi kirjautumistiedoilla. OpenArciin tallennettujen salasanojen käytön vahvistat kerran päivässä kullekin agentille.
- 3D-grafiikkaa sisältävät taustavälilehdet vapauttavat näyttömuistinsa.
- Sivustokuvakkeet pysyvät sivupalkissa yhteyden katkettua.
- Kirjaimet, joiden häntä ulottuu rivin alle, kuten g ja y, eivät enää leikkaudu nimiöissä ja tekstikentissä.
- Kävimme käyttöliittymän läpi 46 kielellä, korjasimme väärät termit ja käänsimme sen, mikä oli jäänyt englanniksi.

## Mac

- Käytä iCloud-avainnipun ja 1Passwordin pääsyavaimia Google Chromen ikkunan kautta. OpenArc tarjoaa ensin omaa pääsyavaintaan. Asetus on päällä, kun Google Chrome on asennettu.
- Applen sirulle ja Intelille on nyt erilliset lataukset, joista kumpikin on noin puolet pienempi. Yleisversion levykuva on edelleen saatavilla, ja päivitykset valitsevat Macillesi oikean version.
- Asenna Homebrew'lla: `brew install levochkaa/tap/openarc`.

## Windows ja Linux

- Valitse versio kohdassa ”Asetukset” ▸ ”Yleiset”. Oletusversiossa on vain Chromen moottori, ja sen lataus on pienempi. ”Täysi” lisää Ladybirdin. Kahdessa muussa versiossa on vain Ladybird tai vain järjestelmän verkkonäkymä.
- Ennen tätä julkaisua tehdyt Windows- ja AppImage-asennukset pysyvät versiossa ”Täysi”. Paketti `openarc` (apt ja dnf) ei enää sisällä Ladybirdiä: säilytä se asentamalla `openarc-full`.

## Linux

- Linuxissa voit asentaa OpenArcin myös Flatpakilla, Nixillä tai Arch PKGBUILDilla.
- Tuonti löytää Linuxissa Firefoxin ja LibreWolfin uudemmat profiilikansiot.
