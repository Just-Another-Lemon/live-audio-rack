# Oma Live Audio -ääniajuri: mitä BlackHolesta opittiin ja miten oma ajuri rakennetaan

Tässä dokumentissa on kaksi asiaa. Ensin kerrotaan, miten BlackHole-ajuri toimii. Sen jälkeen kuvataan oman "Live Audio" -ajurin suunnitelma.

Lähde on BlackHolen GitHub-versio `6008d29` (marraskuu 2026). BlackHole on yksi C-tiedosto, `BlackHole/BlackHole.c`, jossa on 4630 riviä. Sen rakenne ja kommentit tulevat suurelta osin Applen NullAudio-esimerkkiajurista.

BlackHolen lisenssi on GPL-3.0. Siksi omaan ajuriin ei kopioida BlackHolen koodia. Oma ajuri kirjoitetaan Applen `AudioServerPlugIn.h`-rajapinnan pohjalta, ja BlackHolesta otetaan vain ideat.

## 1. BlackHolen tärkeimmät ominaisuudet

### 1.1 Ajuri on CFPlugIn-paketti, jonka macOS:n äänipalvelu lataa

- Ajuri on `.driver`-paketti. Se asennetaan kansioon `/Library/Audio/Plug-Ins/HAL`. Omistaja on `root:wheel`, kansioiden oikeudet ovat 755 ja tiedostojen 644.
- Paketin `Info.plist` kertoo macOS:lle kaksi asiaa. Avain `CFPlugInTypes` sanoo, että paketti on äänipalvelun liitännäinen (tyypin UUID `443ABAB8-E7B3-491A-B985-BEB9187030DB`). Avain `CFPlugInFactories` nimeää funktion, joka luo ajurin.
- Äänipalvelu `coreaudiod` lataa ajurin vasta, kun palvelu käynnistyy uudelleen. BlackHole käyttää komentoa `sudo killall -9 coreaudiod`.
- BlackHolen virallinen versio on allekirjoitettu Applen kehittäjätunnuksella ja notarisoitu. Ohjeet eivät kerro, lataako `coreaudiod` paikallisesti allekirjoitetun ajurin. Tämä on testattava itse.

### 1.2 Ajurin rajapinta on 23 funktion taulukko

- Tehdasfunktio palauttaa osoittimen taulukkoon, jossa on 23 funktiota. Rakenne on COM-tyyppinen: `QueryInterface`, `AddRef` ja `Release` ensin, sitten ajurin omat funktiot.
- `Initialize` tallentaa äänipalvelun "host"-viittauksen. Samalla se laskee, montako järjestelmäkellon tikkiä yksi näyte kestää (`mach_timebase_info`).
- Kaikki objektit ovat kiinteitä, ja niillä on kiinteät numerot: liitännäinen (1), "box" (2), laite (3), sisääntulovirta (4), äänenvoimakkuus ja mykistys, ulostulovirta (7), kellolähde ja toinen laite (12). Kiinteät numerot tekevät ajurista paljon yksinkertaisemman.

### 1.3 Jokainen objekti vastaa ominaisuuskyselyihin neljällä funktiolla

- Äänipalvelu kysyy kaiken tiedon ominaisuuksina (property). Jokaisella objektityypillä on neljä funktiota: onko ominaisuus olemassa, voiko sitä muuttaa, montako tavua arvo vie ja mikä arvo on.
- Laitteen tärkeimmät ominaisuudet ovat nimi, valmistaja, `DeviceUID`, `ModelUID`, kuljetustyyppi (`Virtual`), `IsAlive`, `IsRunning`, `CanBeDefaultDevice`, viive (`Latency`), turvaväli (`SafetyOffset`), virrat (`Streams`), näytetaajuus, sallitut näytetaajuudet, `ZeroTimeStampPeriod`, `IsHidden` ja kanavajärjestys.
- Virran (stream) tärkeimmät ominaisuudet ovat suunta (sisään tai ulos), aloituskanava ja näyteformaatti. Formaatti on 32-bittinen float-PCM.

### 1.4 Laitteen kello perustuu järjestelmän kelloon

- Laitteella ei ole oikeaa laitteistokelloa. Funktio `GetZeroTimeStamp` laskee kellon järjestelmän kellosta `mach_absolute_time()`.
- Funktio palauttaa parin "näyteaika ja järjestelmäaika". Pari siirtyy eteenpäin aina, kun 16384 näytettä on kulunut. Äänipalvelu laskee näiden pisteiden välistä kaikki muut ajat.
- BlackHolessa on myös säädettävä kello ("pitch"). Sillä kellon nopeutta voi muuttaa hieman. Omassa ajurissa sitä ei tarvita.

### 1.5 Ääni kulkee rengaspuskurin kautta

- `WillDoIOOperation` kertoo, että ajuri tekee kaksi toimintoa: `ReadInput` (sovellus lukee mikrofonia) ja `WriteMix` (sovellus kirjoittaa kaiuttimeen).
- `DoIOOperation` kopioi äänen rengaspuskuriin ja sieltä pois. Paikka puskurissa on näyteaika jaettuna puskurin koolla (jakojäännös). Kun kopio ylittää puskurin lopun, se tehdään kahdessa osassa.
- Kirjoittaja käyttää ulostulon aikaa (`mOutputTime`) ja lukija sisääntulon aikaa (`mInputTime`). Äänipalvelu asettaa nämä ajat niin, että lukija on aina hieman kirjoittajan jäljessä.
- Jos kukaan ei ole kirjoittanut ääntä vähään aikaan, lukija saa hiljaisuutta, ja puskuri tyhjennetään. Ilman tätä tarkistusta vanha ääni toistuisi silmukassa.
- Rengaspuskuri varataan, kun ensimmäinen sovellus aloittaa äänen (`StartIO`). Puskuri vapautetaan, kun viimeinen sovellus lopettaa (`StopIO`). Laskuri pitää kirjaa käyttäjistä.

### 1.6 Piilotettu peililaite on juuri se ratkaisu, jota tarvitsemme

- BlackHolessa on toinen laite, "Mirror", joka on oletuksena piilotettu (`kAudioDevicePropertyIsHidden`).
- Molemmat laitteet käyttävät samoja virtoja ja samaa rengaspuskuria. Ääni, joka kirjoitetaan toiseen laitteeseen, kuuluu toisen laitteen mikrofonissa.
- Piilotettu laite ei näy laitelistoissa, eli Meet ei näe sitä. Oma sovellus löytää sen kuitenkin sen UID-tunnisteella (`kAudioHardwarePropertyTranslateUIDToDevice`).
- BlackHolen ohje ehdottaa juuri tätä käyttöä: käyttäjä näkee pelkän mikrofonin, ja sovellus kirjoittaa äänen piilotettuun laitteeseen.

### 1.7 Muut ominaisuudet ovat vapaaehtoisia

- Näytetaajuuden vaihto kulkee kahden vaiheen kautta: ajuri pyytää muutosta (`RequestDeviceConfigurationChange`), ja äänipalvelu kutsuu sitten funktiota `PerformDeviceConfigurationChange`.
- Äänenvoimakkuus ja mykistys ovat omia objektejaan.
- Tuettuja näytetaajuuksia on 13, välillä 8–768 kHz. Kanavia voi olla 2–256.

### 1.8 BlackHolen heikkoudet, joita omassa ajurissa vältetään

- Kaksi laitetta voi kirjoittaa samaan puskuriin yhtä aikaa ilman lukkoa. Silloin äänet eivät sekoitu oikein. Omassa ajurissa vain piilotettu laite kirjoittaa ja vain näkyvä laite lukee.
- Tiedon "onko kirjoittajaa" muuttujat ovat funktion sisäisiä staattisia muuttujia. Niitä ei nollata, kun ääni alkaa uudelleen.
- Puolet koodista on ominaisuuksia, joita emme tarvitse: säädettävä kello, äänenvoimakkuus, 13 näytetaajuutta ja muuttuva kanavamäärä.

## 2. Oman ajurin suunnitelma

### 2.1 Ajuri luo kaksi laitetta, joista käyttäjä näkee vain mikrofonin

| Laite | Näkyy muille sovelluksille | Suunta | Kanavia | Käyttäjä |
|---|---|---|---|---|
| Live Audio | Kyllä | Vain sisääntulo (mikrofoni) | 1 (mono) | Google Meet ja muut sovellukset |
| Live Audio Source | Ei (piilotettu) | Vain ulostulo | 1 (mono) | Vain Live Audio -sovellus |

- Molemmat laitteet käyttävät samaa kelloa ja samaa rengaspuskuria.
- Näytetaajuudet ovat 48 kHz (oletus) ja 44,1 kHz.
- Kun Live Audio -sovellus ei kirjoita ääntä, mikrofoni antaa hiljaisuutta.
- Ajurissa ei ole äänenvoimakkuutta, mykistystä eikä säädettävää kelloa.

### 2.2 Ajuri kirjoitetaan C-kielellä ilman Xcode-projektia

- Ajuri on yksi C-tiedosto, arviolta 900–1200 riviä. C on luonteva valinta, koska rajapinta on C-kielinen.
- Paketti rakennetaan komennolla `clang -bundle`. Skripti `scripts/build-driver.sh` tekee paketin ja allekirjoittaa sen paikallisesti.
- Skripti `scripts/install-driver.sh` asentaa ajurin ja käynnistää äänipalvelun uudelleen. Skripti pyytää ylläpitäjän salasanan, joten käyttäjä ajaa sen itse.
- Ajurille tehdään testiohjelma. Se kirjoittaa siniäänen piilotettuun laitteeseen ja tarkistaa, että sama ääni kuuluu Live Audio -mikrofonissa.

### 2.3 Sovellus kirjoittaa piilotettuun laitteeseen suoraan Core Audion kautta

- Sovelluksen äänikirjasto `cpal` ei pysty avaamaan piilotettua laitetta. Sen laitekonstruktori ei ole julkinen.
- Siksi sovellukseen tehdään pieni Core Audio -moduuli. Moduuli hakee laitteen UID-tunnisteella ja kirjoittaa äänen omalla IOProc-funktiollaan.
- Sovelluksen ulostulo lukitaan laitteeseen "Live Audio Source". Räkissä OUT-rivi näyttää nimen "Live Audio".
- Nykyinen kellojen tasaus (DriftReader) säilyy, koska mikrofonilla ja ajurilla on eri kellot.

### 2.4 Riskit on tunnistettu etukäteen

- Paikallisesti allekirjoitettu ajuri ei ehkä lataudu. Jos näin käy, ajuri tarvitsee Applen kehittäjätunnuksella tehdyn allekirjoituksen (Developer ID, noin 99 € vuodessa).
- Virheellinen ajuri voi kaataa äänipalvelun. Silloin kaikki Macin äänet katkeavat, kunnes ajuri poistetaan. Siksi asennusskriptin rinnalle tehdään poistoskripti.
- Ajuri testataan ensin ilman sovellusta testiohjelmalla. Vasta sen jälkeen sovellus siirretään käyttämään ajuria.
