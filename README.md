# Live Audio Rack

Live Audio Rack käsittelee mikrofonin äänen reaaliajassa ja tallentaa sekä raa'an että käsitellyn raidan. Käsitelty ääni menee sovelluksen omaan virtuaalimikrofoniin "Live Audio Rack", joten esimerkiksi Google Meet kuulee sen.

```
Mikrofoni → Studio 68c → Live Audio Rack ─┬→ raw.wav        (raaka ääni)
                                          ├→ processed.wav  (käsitelty ääni)
                                          └→ mikrofoni "Live Audio Rack" → Google Meet
```

## Käsittelyketju tekee äänestä tasaisen ja lämpimän

Ketjussa on kuusi vaihetta tässä järjestyksessä:

| Vaihe | Mitä vaihe tekee |
|---|---|
| Ylipäästösuodin, 80 Hz | Suodin poistaa pöydän tömähdykset ja matalan huminan. |
| Piikkikompressori | Nopea kompressori (0,3 ms, 8:1) leikkaa vain äkilliset kovat piikit. |
| Lämmin kompressori | Hidas kompressori (2,5:1) tasoittaa äänen pehmeästi. Kompressori jäljittelee optisia studiokompressoreita: se mittaa omaa ulostuloaan, käyttää RMS-tasoa ja palautuu lyhyen piikin jälkeen nopeasti mutta pitkän kovan jakson jälkeen hitaasti. |
| Saturaatio | Kevyt putkimainen särö lisää parillisia harmonisia, ja ne kuulostavat lämpimiltä. |
| Limitteri, −1 dBFS | Limitteri estää säröytymisen. Ulostulo ei koskaan ylitä rajaa. |

Kaikki arvot ovat muutettavissa asetustiedostossa.

## Asenna sovellus

1. Rakenna ja asenna oma ääniajuri. Ajuri luo mikrofonin "Live Audio Rack". Macin äänet katkeavat asennuksen aikana muutamaksi sekunniksi, joten älä asenna kesken puhelun.

   ```bash
   ./scripts/build-driver.sh
   sudo ./scripts/install-driver.sh
   ```

2. Rakenna ja asenna valikkorivisovellus kansioon `~/Applications`.

   ```bash
   ./scripts/bundle.sh --install
   ```

3. Käynnistä `Live Audio Rack.app`. Salli mikrofonin käyttö, kun macOS kysyy sitä.
4. Valitse Google Meetin asetuksista mikrofoniksi **Live Audio Rack**.

Jos Macin äänet lakkaavat toimimasta ajurin asennuksen jälkeen, poista ajuri komennolla `sudo ./scripts/uninstall-driver.sh`.

## Oma ääniajuri välittää äänen Meetiin

Ajuri on kansiossa `driver/`. Se luo kaksi laitetta, jotka jakavat saman kellon ja puskurin:

| Laite | Näkyy muille sovelluksille | Tehtävä |
|---|---|---|
| Live Audio Rack | Kyllä | Mikrofoni, jonka Meet ja muut sovellukset valitsevat. |
| Live Audio Rack Source | Ei | Piilotettu ulostulo, johon vain Live Audio Rack kirjoittaa käsitellyn äänen. |

Sovelluksen ulostulo on lukittu tähän ajuriin, eikä sitä voi vaihtaa. Räkin OUT-rivi näyttää lukon ja nimen "Live Audio Rack". Jos ajuria ei ole asennettu, sovellus tallentaa silti ja näyttää räkissä virheilmoituksen. Ajurin suunnittelu on kuvattu tiedostossa `docs/driver-study.md`.

## Säädä ääntä laiteräkin nupeilla

Sovellus avaa käynnistyessään ikkunan, jossa käsittelyketju näkyy vintage-laitteina. Jokainen laite on yksi ketjun vaihe: PRE-1 (esivahvistin), PK-76 (huippukompressori), OPTO-2 (lämmin kompressori), TUBE-12 (putkisaturointi) ja LIM-1 (limitteri).

- Vedä nuppia ylös tai alas, tai käytä hiiren rullaa tai nuolinäppäimiä. Shift tekee säädöstä tarkemman.
- Tuplaklikkaa nuppia, kun haluat palauttaa oletusarvon.
- Laitteen **ON / BYPASS** -kytkin ohittaa koko laitteen.
- Muutos kuuluu heti. Sovellus tallentaa asetukset tiedostoon `config.toml` alle sekunnissa.
- VU-mittarit näyttävät tulevan ja lähtevän äänen tason. Laitteiden mittarit näyttävät, montako desibeliä kompressori vaimentaa (GR, gain reduction).
- Kun suljet ikkunan, ääni kulkee edelleen. Avaa ikkuna uudelleen valikosta **Open Rack…**.

## Etsi paras ääni SP-1-samplerilla

SP-1 nauhoittaa äänesi muistiin ja soittaa sitä silmukkana kuulokkeisiisi. Kun käännät nuppeja, kuulet muutoksen heti omalla äänelläsi.

1. Paina **REC** ja puhu muutama lause tavalliseen tapaan.
2. Paina **STOP**. Näyttöön tulee äänesi aaltomuoto. Sample voi olla enintään 60 sekuntia.
3. Paina **PLAY**. Sample soi silmukkana järjestelmän oletusulostuloon, esimerkiksi AirPodseihin.
4. Käännä nuppeja, kunnes ääni kuulostaa hyvältä. Asetukset tallentuvat samalla tavalla kuin live-äänessä.
5. Paina **LISTEN TO**, kun haluat verrata käsiteltyä (PROCESSED) ja raakaa (RAW) ääntä.

Toisto ei mene Meetiin: live-ääni kulkee Live Audio Rack -mikrofoniin koko ajan erikseen. Toiston aikana VU-mittarit näyttävät samplen tasot. Jos haluat toiston muuhun laitteeseen kuin oletusulostuloon, kirjoita laitteen nimi asetukseen `devices.monitor`. Sample katoaa, kun suljet sovelluksen.

## Käytä valikkorivisovellusta

Valikkorivillä näkyy mikrofonikuvake. Valikon tekstit ovat englanniksi. Valikossa on nämä toiminnot:

- **Open Rack…** avaa laiteräkki-ikkunan.
- **Start Recording / Stop Recording** tallentaa kaksi mono-WAV-tiedostoa kansioon, joka on asetuksessa `recording.directory`. Nauhoituksen aikana valikkorivillä näkyy aika, esimerkiksi `● 01:23`.
- **Processing On** valitsee, kuuleeko Meet käsitellyn vai raa'an äänen. Valinnalla voit vertailla ääniä. Tallennettu käsitelty raita on aina käsitelty.
- **Edit Settings File…** avaa asetustiedoston TextEditissä.
- **Reload Settings** ottaa käsin muutetut asetukset käyttöön.
- Sovellus kirjoittaa tapahtumat lokiin `~/Library/Logs/LiveAudioRack.log`.

## Käytä komentorivityökalua

Komentorivityökalu on tiedosto `target/release/live-audio`. Komennot ovat nämä:

```bash
live-audio list                         # näytä äänilaitteet
live-audio run                          # käsittele ääntä, näytä tasomittari
live-audio run --record                 # käsittele ja tallenna
live-audio run --record --no-output     # tallenna ilman Meet-ulostuloa
live-audio process tallenne_raw.wav     # käsittele vanha raakatallenne uudelleen
live-audio config init                  # luo asetustiedosto oletusarvoilla
live-audio config show                  # näytä voimassa olevat asetukset
```

`process`-komento on hyödyllinen, kun haluat kokeilla uusia asetuksia vanhaan raakaraitaan.

## Muuta asetuksia tiedostossa `~/.config/live-audio/config.toml`

Luo tiedosto komennolla `live-audio config init`. Tiedostoon tarvitsee kirjoittaa vain ne arvot, jotka haluat muuttaa. Muut arvot pysyvät oletusarvoina. Tärkeimmät arvot ovat nämä:

| Arvo | Oletus | Selitys |
|---|---|---|
| `devices.input` | `Studio 68c` | Sisääntulolaitteen nimi tai sen osa. |
| `devices.input_channel` | `1` | Äänikortin kanava, jossa mikrofoni on. |
| `devices.live_output` | `true` | Lähettää käsitellyn äänen Live Audio Rack -mikrofoniin. Arvo `false` tarkoittaa pelkkää tallennusta. |
| `devices.monitor` | tyhjä | Laite, johon SP-1 soittaa samplen. Tyhjä arvo tarkoittaa järjestelmän oletusulostuloa. |
| `processing.input_gain_db` | `0` | Vahvistus ennen käsittelyä. |
| `processing.warm_compressor.threshold_db` | `-26` | Taso, josta lämmin kompressori alkaa toimia. |
| `processing.saturation.drive_db` | `4` | Särön määrä. Suurempi arvo antaa lämpimämmän ja karheamman äänen. |
| `recording.directory` | `~/Music/Live Audio Rack` | Tallennuskansio. |

## Tekninen toteutus on kevyt

- Sovellus on kirjoitettu Rustilla. Äänilaitteet toimivat `cpal`-kirjaston kautta suoraan macOS:n Core Audion päällä.
- Äänen käsittely ei varaa muistia eikä odota lukkoja. Levylle kirjoitus tapahtuu erillisessä säikeessä.
- Sovellus kirjoittaa ajuriin suoraan Core Audion kautta, koska `cpal` ei pysty avaamaan piilotettua laitetta.
- Studio 68c:llä ja ajurilla on eri kellot. Sovellus korjaa kellojen erotuksen säätämällä uudelleennäytteistystä hieman, joten ääni ei ala rätistä pitkässäkään puhelussa.
- Tallenteet ovat 32-bittisiä float-WAV-tiedostoja. Raaka ja käsitelty raita ovat näytteen tarkkuudella samassa tahdissa.
- Viive Meetiin on noin 30 ms.

## Tunnetut rajoitukset

- Google Meet käyttää omaa melunvaimennusta ja äänenvoimakkuuden säätöä. Ne voivat osittain muuttaa käsiteltyä ääntä.
- Jos irrotat äänikortin, valitse valikosta **Reload Settings**.
- Laiteräkki-ikkuna käyttää macOS:n WebKitiä. Auki ollessaan se vie noin 40 Mt muistia ja noin 10 % yhdestä prosessoriytimestä.
- Kun tallennat asetukset nupeilla, sovellus kirjoittaa tiedoston `config.toml` uudelleen. Tiedostoon käsin kirjoitetut kommentit katoavat.

## Testaa koodi

```bash
cargo test
```
