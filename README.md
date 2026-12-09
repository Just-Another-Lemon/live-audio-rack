# Live Audio

Live Audio käsittelee mikrofonin äänen reaaliajassa ja tallentaa sekä raa'an että käsitellyn raidan. Käsitelty ääni menee virtuaalimikrofoniin, joten esimerkiksi Google Meet kuulee sen.

```
Mikrofoni → Studio 68c → Live Audio ─┬→ raw.wav        (raaka ääni)
                                     ├→ processed.wav  (käsitelty ääni)
                                     └→ BlackHole 2ch → Google Meet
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

1. Asenna BlackHole 2ch, jos sitä ei ole asennettu.

   ```bash
   brew install blackhole-2ch
   ```

2. Rakenna ja asenna valikkorivisovellus kansioon `~/Applications`.

   ```bash
   ./scripts/bundle.sh --install
   ```

3. Käynnistä `Live Audio.app`. Salli mikrofonin käyttö, kun macOS kysyy sitä.
4. Valitse Google Meetin asetuksista mikrofoniksi **BlackHole 2ch**.

## Käytä valikkorivisovellusta

Valikkorivillä näkyy mikrofonikuvake. Valikossa on nämä toiminnot:

- **Aloita nauhoitus / Lopeta nauhoitus** tallentaa kaksi WAV-tiedostoa kansioon `~/Music/Live Audio`. Nauhoituksen aikana valikkorivillä näkyy aika, esimerkiksi `● 01:23`.
- **Käsittely päällä** valitsee, kuuleeko Meet käsitellyn vai raa'an äänen. Valinnalla voit vertailla ääniä. Tallennettu käsitelty raita on aina käsitelty.
- **Muokkaa asetuksia** avaa asetustiedoston TextEditissä.
- **Lataa asetukset uudelleen** ottaa muutetut asetukset käyttöön.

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
| `devices.output` | `BlackHole 2ch` | Ulostulolaite. Tyhjä arvo tarkoittaa pelkkää tallennusta. |
| `processing.input_gain_db` | `0` | Vahvistus ennen käsittelyä. |
| `processing.warm_compressor.threshold_db` | `-26` | Taso, josta lämmin kompressori alkaa toimia. |
| `processing.saturation.drive_db` | `4` | Särön määrä. Suurempi arvo antaa lämpimämmän ja karheamman äänen. |
| `recording.directory` | `~/Music/Live Audio` | Tallennuskansio. |

## Tekninen toteutus on kevyt

- Sovellus on kirjoitettu Rustilla. Äänilaitteet toimivat `cpal`-kirjaston kautta suoraan macOS:n Core Audion päällä.
- Äänen käsittely ei varaa muistia eikä odota lukkoja. Levylle kirjoitus tapahtuu erillisessä säikeessä.
- Studio 68c:llä ja BlackHolella on eri kellot. Sovellus korjaa kellojen erotuksen säätämällä uudelleennäytteistystä hieman, joten ääni ei ala rätistä pitkässäkään puhelussa.
- Tallenteet ovat 32-bittisiä float-WAV-tiedostoja. Raaka ja käsitelty raita ovat näytteen tarkkuudella samassa tahdissa.
- Viive Meetiin on noin 30 ms.

## Tunnetut rajoitukset

- Google Meet käyttää omaa melunvaimennusta ja äänenvoimakkuuden säätöä. Ne voivat osittain muuttaa käsiteltyä ääntä.
- Jos irrotat äänikortin, valitse valikosta **Lataa asetukset uudelleen**.
- Meetissä mikrofonin nimi on "BlackHole 2ch". Oman nimen saa vain omalla ääniajurilla.

## Testaa koodi

```bash
cargo test
```
