OpenArc 0.6.1 zadržava video na vidiku kada napustite prozor, ponovno pokreće proširenja Manifest V2 i omogućuje odabir izdanja u sustavima Windows i Linux.

## Na svim računalima

- Ako napustite prozor dok se reproducira video, on prelazi u sliku u slici. Kada se vratite, i video se vraća na svoju karticu. To se isključuje jednom postavkom u odjeljku „Napredno“.
- „Povratak na karticu“ u načinu slike u slici sada prozor OpenArca dovodi u prvi plan.
- Proširenja Manifest V2 i dalje rade, uključujući puni uBlock Origin.
- Bočne ploče proširenja koje se mijenjaju od kartice do kartice ponovno se otvaraju, a skočni prozori koji se sami zatvaraju nestaju. Prikvačena proširenja i gumbi alatne trake imaju isti oblik i isto isticanje pri prelasku mišem.
- Agenti se mogu prijavljivati podacima iz vašeg 1Passworda. Korištenje lozinki spremljenih u OpenArcu potvrđujete jednom dnevno za svakog agenta.
- Kartice u pozadini s 3D grafikom oslobađaju grafičku memoriju.
- Ikone web-mjesta ostaju u bočnoj traci nakon prekida veze.
- Slova s repićima, kao što su g i y, više nisu odrezana u oznakama i tekstnim poljima.
- Pregledali smo sučelje na 46 jezika, ispravili pogrešne pojmove i preveli ono što je ostalo na engleskom.

## Mac

- Koristite pristupne ključeve iz iCloud privjeska ključeva i 1Passworda kroz prozor Google Chromea. OpenArc najprije nudi vlastiti pristupni ključ. Postavka je uključena kada je instaliran Google Chrome.
- Apple Silicon i Intel sada imaju zasebna preuzimanja, svako otprilike upola manje. Univerzalna slika diska i dalje je dostupna, a ažuriranja odabiru pravu verziju za vaš Mac.
- Instalacija putem Homebrewa: `brew install levochkaa/tap/openarc`.

## Windows i Linux

- Odaberite izdanje u odjeljku Postavke ▸ Općenito. Zadano ima samo Chromeov mehanizam i manje je za preuzimanje. Izdanje Puno dodaje i Ladybird. Još dva izdanja sadrže samo Ladybird ili samo web-prikaz sustava.
- Instalacije za Windows i AppImage starije od ove verzije ostaju na punom izdanju. Paket `openarc` za apt i dnf više ne uključuje Ladybird: da biste ga zadržali, instalirajte `openarc-full`.

## Linux

- Na Linuxu OpenArc možete instalirati i putem Flatpaka, Nixa ili Arch PKGBUILD-a.
- Uvoz na Linuxu pronalazi novije mape profila Firefox i LibreWolf.
