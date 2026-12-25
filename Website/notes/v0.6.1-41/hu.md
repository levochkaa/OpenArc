Az OpenArc 0.6.1 szem előtt tartja a videót, amikor elhagyja az ablakot, újra futtatja a Manifest V2 bővítményeket, Windowson és Linuxon pedig kiadást is választhat.

## Minden számítógépen

- Ha videólejátszás közben elhagyja az ablakot, a videó átkerül a „Kép a képben” módba. Amikor visszatér, a videó is visszakerül a lapjára. Ezt a „Speciális” részben egyetlen beállítással kikapcsolhatja.
- A „Kép a képben” mód „Vissza a lapra” gombja mostantól előtérbe hozza az OpenArc ablakát.
- A Manifest V2 bővítmények továbbra is működnek, a teljes uBlock Origin is.
- A bővítmények laponként változó oldalsó paneljei újra megnyílnak, az önmagukat bezáró felugró ablakok pedig eltűnnek. A rögzített bővítmények és az eszköztár gombjai egyforma alakot kaptak, és egyformán emelkednek ki, ha föléjük viszi a mutatót.
- Az ügynökök az 1Passwordben tárolt bejelentkezési adataival is be tudnak jelentkezni. Az OpenArcban mentett jelszavak használatát ügynökönként naponta egyszer kell jóváhagynia.
- A 3D grafikát megjelenítő háttérlapok felszabadítják a videomemóriát.
- A webhelyek ikonjai a kapcsolat megszakadása után is az oldalsávon maradnak.
- A lelógó szárú betűk, például a g és az y, már nem vágódnak le a feliratokban és a szövegmezőkben.
- Átnéztük a felületet 46 nyelven, kijavítottuk a hibás kifejezéseket, és lefordítottuk, ami angolul maradt.

## Mac

- Az iCloud Kulcskarika és az 1Password azonosítókulcsait a Google Chrome ablakán keresztül használhatja. Az OpenArc először a saját azonosítókulcsát kínálja fel. A beállítás be van kapcsolva, ha a Google Chrome telepítve van.
- Az Apple-chiphez és az Intelhez mostantól külön letöltés tartozik, mindkettő nagyjából feleakkora. Az univerzális lemezkép továbbra is elérhető, a frissítések pedig a Macjéhez megfelelő változatot választják.
- Telepítés Homebrew-val: `brew install levochkaa/tap/openarc`.

## Windows és Linux

- Válasszon kiadást a „Beállítások” ▸ „Általános” részben. Az alapértelmezett kiadásban csak a Chrome motorja van, és kisebb a letöltése. A „Teljes” a Ladybirdöt is tartalmazza. Két további kiadásban csak a Ladybird vagy csak a rendszer webnézete van.
- Az ennél a verziónál korábbi Windows- és AppImage-telepítések a „Teljes” kiadáson maradnak. Az apt és a dnf `openarc` csomagja már nem tartalmazza a Ladybirdöt: ha meg szeretné tartani, telepítse az `openarc-full` csomagot.

## Linux

- Linuxon az OpenArcot Flatpakkal, Nixszel vagy az Arch PKGBUILD segítségével is telepítheti.
- Az importálás Linuxon megtalálja a Firefox és a LibreWolf újabb profilmappáit.
