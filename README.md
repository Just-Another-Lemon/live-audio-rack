<p align="center">
  <img src="docs/images/icon.png" width="128" height="128" alt="Live Audio Rack app icon: a black studio knob with an amber scale">
</p>

<h1 align="center">Live Audio Rack</h1>

<p align="center">A studio voice in every video call on your Mac.</p>

<p align="center">
  <a href="https://github.com/Just-Another-Lemon/live-audio-rack/releases/latest"><img src="https://img.shields.io/github/v/release/Just-Another-Lemon/live-audio-rack?label=version&color=f2b84b" alt="Latest version"></a>
  <img src="https://img.shields.io/badge/macOS-13%20or%20newer-555" alt="macOS 13 or newer">
  <img src="https://img.shields.io/badge/Apple%20Silicon%20and%20Intel-555" alt="Apple Silicon and Intel">
  <a href="https://github.com/Just-Another-Lemon/live-audio-rack/releases"><img src="https://img.shields.io/github/downloads/Just-Another-Lemon/live-audio-rack/total?color=555" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-PolyForm%20Shield-555" alt="License: PolyForm Shield 1.0.0"></a>
</p>

<p align="center">
  <a href="https://github.com/Just-Another-Lemon/live-audio-rack/releases/latest/download/LiveAudioRack.pkg"><b>Download Live Audio Rack for Mac</b></a>
</p>

<p align="center">
  <img src="docs/images/rack-simple.png" width="880" alt="The Live Audio Rack window in the simple view: the MA-1 input meter, the VX-1 unit with a preset and the COMPRESSION and WARMTH knobs, and the OUT-1 output meter">
</p>

## Live Audio Rack is ready in three steps

Live Audio Rack makes your microphone sound like a studio voice in Google Meet, Zoom, Teams and every other call app. It processes your voice live and sends it to a new microphone called **Live Audio Rack**.

Live Audio Rack works only on Mac at the moment. You need macOS 13 Ventura or newer, on Apple Silicon or Intel. The app is free.

1. Download [LiveAudioRack.pkg](https://github.com/Just-Another-Lemon/live-audio-rack/releases/latest/download/LiveAudioRack.pkg).
2. Open the downloaded file and follow the installer. It asks for your Mac password.
3. In your call app, select the microphone **Live Audio Rack**.

The sections below explain the install, every control and the settings in detail.

## Live Audio Rack solves the problem of thin and uneven call audio

A good microphone still sounds uneven in a video call. Quiet words get lost, loud words are too loud, and the voice sounds thin. Radio and podcast studios fix this with hardware compressors and limiters. Video call apps do not let you put such processing between your microphone and the call.

Live Audio Rack puts the processing between your microphone and the call. It can also record your raw and your processed voice at the same time:

```
Your microphone ─→ Live Audio Rack ─┬─→ "Live Audio Rack" microphone ─→ Meet, Zoom, Teams…
                                    ├─→ raw.wav        (your voice as the microphone heard it)
                                    └─→ processed.wav  (your voice as the call heard it)
```

The processing chain does these things in order:

1. A noise gate can turn down the background while you do not speak.
2. A fast compressor catches sudden loud peaks.
3. A slow, smooth compressor makes the level even.
4. Light tube saturation makes the voice warmer.
5. A gentle equalizer adjusts the tone.
6. A limiter makes sure that the sound never distorts.

The app has its own audio driver, so you do not need other tools such as BlackHole or Loopback. The delay from your microphone to the call is about 30 ms, which nobody notices.

## It works with any microphone and audio interface that your Mac can use

Live Audio Rack takes its input from any input device that macOS shows in **System Settings → Sound → Input**:

- USB and Thunderbolt audio interfaces, for example Focusrite, PreSonus, Universal Audio, MOTU or RME, with any number of channels
- USB microphones
- The built-in microphone of a MacBook or iMac
- Bluetooth headsets and AirPods
- An iPhone used as a microphone (Continuity)
- Virtual devices, for example BlackHole or an aggregate device

You select the device and the input channel in the rack. The app accepts any sample rate, for example 16, 44.1, 48, 96 or 192 kHz, and converts it to the 48 kHz of the "Live Audio Rack" microphone. It also follows the small clock difference between two devices, so the sound stays clean in a long call. The sampler plays to any headphones or speakers.

## Install Live Audio Rack with the installer, step by step

The installer is signed by the developer and checked by Apple, so macOS opens it without warnings. It works on Apple Silicon and Intel Macs with macOS 13 Ventura or newer.

1. Download [LiveAudioRack.pkg](https://github.com/Just-Another-Lemon/live-audio-rack/releases/latest/download/LiveAudioRack.pkg). Every [release](https://github.com/Just-Another-Lemon/live-audio-rack/releases) also has the same installer with the version in its name, for example `LiveAudioRack-0.5.0.pkg`.
2. Open the downloaded file and follow the steps. The installer asks for your Mac password, because the audio driver goes into a system folder. Do not install during a call: all Mac audio stops for a few seconds at the end.
3. Live Audio Rack starts by itself. Allow microphone access when macOS asks.
4. In the rack window, select your microphone under the **INPUT** meter. If you use an audio interface, also select the channel that your microphone is connected to.
5. In Google Meet, Zoom or another app, select the microphone **Live Audio Rack**.

The installer puts two things on your Mac:

| Item | Location |
|---|---|
| The app | `/Applications/Live Audio Rack.app` |
| The audio driver that creates the "Live Audio Rack" microphone | `/Library/Audio/Plug-Ins/HAL/LiveAudioRack.driver` |

A microphone icon in the menu bar shows that the app runs.

### Update to a new version

Download the new installer from the [latest release](https://github.com/Just-Another-Lemon/live-audio-rack/releases/latest) and open it. It replaces the old version and keeps your settings.

### Uninstall Live Audio Rack

Quit Live Audio Rack from its menu bar icon. Then paste this command into Terminal. It removes the app and the driver and asks for your password. All Mac audio stops for a few seconds.

```bash
sudo rm -rf "/Applications/Live Audio Rack.app" /Library/Audio/Plug-Ins/HAL/LiveAudioRack.driver && sudo killall coreaudiod
```

Your settings and recordings stay. To also remove them, delete the folder `~/.config/live-audio` and the recordings in `~/Music/Live Audio Rack`.

## You can also build Live Audio Rack from source

Build from source if you want to change the code. The install script builds the app and the driver on your Mac and installs them. You need these tools:

| Requirement | Why it is needed |
|---|---|
| Xcode Command Line Tools | They contain the compiler that builds the driver. Install them with `xcode-select --install`. |
| Rust | Rust builds the app. Install it from [rustup.rs](https://rustup.rs). |
| About 2 GB of free disk space | Rust and the build files need this space. The number is an estimate. |

1. Download the code and go to its folder.

   ```bash
   git clone https://github.com/Just-Another-Lemon/live-audio-rack.git
   cd live-audio-rack
   ```

2. Run the install script. It asks for your password, and all Mac audio stops for a few seconds when the driver installs.

   ```bash
   ./scripts/install.sh
   ```

A build from source goes to `~/Applications/Live Audio Rack.app`. To update, run `git pull` and the install script again. To uninstall, run `./scripts/uninstall.sh`.

## The simple view needs only three knobs

The rack window opens in the simple view. It shows MA-1 at the top, VX-1 in the middle and OUT-1 at the bottom. Press **DETAILED VIEW** in VX-1 to see all units, and press **SIMPLE VIEW** to go back. The app remembers the view. VX-1 is the case of the other units: in the detailed view its brown case opens downward, and the units drop into it one at a time. If macOS has Reduce motion on, the view changes without the animation.

### VX-1 Voice Control sets the whole rack with presets and two knobs

| Control | What it does |
|---|---|
| PRESET | The list chooses a preset. A preset sets all units at once. It does not change INPUT or the final VOLUME, because those depend on your microphone and your call. "CHANGED" shows that you turned a knob after you chose the preset. |
| SAVE AS… | The button saves all current settings as your own preset. Type a name and press SAVE. A preset with the same name is replaced. |
| DELETE | The button deletes the chosen preset of your own. Click it twice. Built-in presets cannot be deleted. |
| INPUT | The knob sets the input level. It is the same control as GAIN in PRE-1. |
| COMPRESSION | The knob sets how even the level of your voice is, from 0 to 10. It turns both compressors: OPTO-2 about twice as much as PK-76. OPTO-2 makes the level even, and PK-76 only catches peaks. |
| WARMTH | The knob sets how warm the voice sounds, from 0 to 10. It sets the drive and the asymmetry of TUBE-12. |
| DETAILED VIEW / SIMPLE VIEW | The button switches between the two views. |

These are the built-in presets:

| Preset | Use it for |
|---|---|
| Clear meeting | Video calls. Medium compression and a gentle noise gate that turns the pauses down by 15 dB. |
| Natural voice | A voice that sounds almost unprocessed. Light compression and little warmth. |
| Podcast | Recordings and talks. Stronger compression for an even, close sound. |
| Radio presence | A loud, dense radio sound. Strong compression and clear warmth. |
| Noisy room | A room with hum, traffic or a fan. A higher high-pass filter and a stronger noise gate. |
| Warm and soft | A soft, round sound for a calm voice. Light compression and a lot of warmth. |

A preset turns the knobs of the units in the detailed view. You can choose a preset and then adjust single units in the detailed view.

## The detailed view has ten units, from your microphone at the top to the call at the bottom

<p align="center">
  <img src="docs/images/rack-detailed.png" width="880" alt="The Live Audio Rack window in the detailed view: the VX-1 case is open and shows SP-1, PRE-1, GATE-1, PK-76, OPTO-2, TUBE-12, EQ-3 and LIM-1 between MA-1 and OUT-1">
</p>

The sound goes through the units from top to bottom. MA-1 shows what comes in. OUT-1 shows what goes to the call.

Every knob works the same way:

- Drag a knob up or down to turn it. Hold Shift for fine adjustment.
- Click a knob and use the arrow keys for small steps.
- Double-click a knob to reset it to its default value.
- The scroll wheel does not turn the knobs. You can scroll the rack without changing a setting by accident.
- Every change is heard at once and saved automatically.

Most units have an **ON / BYPASS** switch. BYPASS removes that unit from the chain. Its knobs then look dim.

### MA-1 Master shows the input and controls the recording

| Control | What it does |
|---|---|
| INPUT meter | The meter shows the peak level of your microphone in dBFS. 0 dBFS is the highest level that digital audio can have. Good speech peaks are between −20 and −6. |
| Input device selector | The selector chooses the microphone or audio interface. The app itself is not in the list, because it would then listen to its own output. |
| Channel selector | The selector chooses the input channel of an audio interface, for example CH 1 for the first microphone input. It is hidden when the device has only one channel. |
| Red record button | The button starts and stops the recording of two WAV files: raw and processed. The button glows while it records. |
| Time display | The display shows the recording time. After a recording, it shows the name of the saved file. |
| PROCESSING ON / BYPASS (RAW AUDIO) | The button chooses whether the call hears the processed or the raw voice. Use it to compare. The processed recording file is always processed. |
| OPEN RECORDINGS FOLDER | The button opens the recordings folder in Finder. |

### SP-1 Audition Sampler lets you tune the sound with your own voice

The sampler records a short sample of your voice and plays it in a loop to your headphones. You turn the knobs and hear the change while the loop plays. The sample does not go to the call.

| Control | What it does |
|---|---|
| Waveform display | The display shows the waveform of the sample. While you record, the waveform grows from left to right. |
| Trim handles | The two handles at the left and right edges set the part of the sample that loops. Drag them to cut off silence at the start and end. You can move them while the sample plays. Double-click a handle to move it back to the edge. |
| REC / STOP | REC starts the recording of a sample. STOP ends it. A sample can be 60 seconds long. |
| PLAY / STOP | PLAY loops the sample to your default audio output, for example headphones. STOP ends the loop. |
| LISTENING TO PROCESSED / RAW | The button switches the loop between the processed and the raw voice. The text shows which one you hear now. |

To use the sampler, press REC, say a few sentences and press STOP. Then press PLAY and turn the knobs until you like the sound. Use headphones, so that the loop does not go back into your microphone.

### PRE-1 Preamp sets the level and removes rumble

| Control | What it does |
|---|---|
| GAIN | Gain sets the level before all processing, from −12 to +24 dB. Turn it up if the INPUT level is low. |
| HIGH-PASS | The filter removes sound below this frequency, from 20 to 300 Hz. It removes desk knocks, hum and breath noise. 80 to 100 Hz suits most voices. |

### GATE-1 Noise Gate turns the background down while you do not speak

The gate lets the sound through only when your voice is louder than the threshold. In the pauses it turns the sound down, so the call does not hear the keyboard, a fan or the room. The gate is off when you install the app. Turn it on with its ON / BYPASS switch.

The gate comes right after PRE-1, before the compressors. The compressors make quiet sounds louder, so the gate must see the level before them.

| Control | What it does |
|---|---|
| THRESHOLD | The gate opens when the level is above this value, from −80 to −10 dB. Set it above the level of your background and below your quietest words. The gate closes only 6 dB under the threshold, so a level near the threshold does not make it flutter. |
| RANGE | Range sets how much the closed gate turns the sound down, from 0 to 60 dB. 20 to 30 dB sounds natural. A very high value makes the pauses fully silent, and the call can sound cut off. |
| ATTACK | Attack sets how fast the gate opens, from 0.1 to 20 ms. A fast attack keeps the start of each word. |
| HOLD | Hold keeps the gate open for this time after the voice stops, from 0 to 500 ms. It keeps the gate open in short pauses between words. |
| RELEASE | Release sets how slowly the gate closes after the hold, from 20 to 1000 ms. A slow release makes the ends of words fade naturally. |
| OPEN / CLOSED light | The green light is on while the gate is open. GR shows how many dB the gate turns the sound down now. |

To set the gate, turn it on and be silent. Turn THRESHOLD up until the light goes off. Then speak quietly and check that the light comes on at every word. A gate does not remove a sound that is as loud as your voice, for example a person who speaks near you.

<p align="center">
  <img src="docs/images/rack-closeup.png" width="880" alt="A close view of the PK-76, OPTO-2 and TUBE-12 units with their knobs, the gain reduction meters and the glowing tubes">
</p>

### PK-76 Peak Compressor catches sudden loud sounds

This is a very fast compressor. It reduces only short peaks, for example when you laugh or say a hard consonant.

| Control | What it does |
|---|---|
| THRESHOLD | The compressor reduces sounds that are louder than this level, from −30 to 0 dB. A lower value catches more peaks. |
| RATIO | The ratio sets how much the compressor reduces a peak, from 2:1 to 20:1. 8:1 means that 8 dB above the threshold becomes 1 dB. |
| ATTACK | Attack sets how fast the compressor reacts, from 0.1 to 5 ms. |
| RELEASE | Release sets how fast the compressor lets go after a peak, from 10 to 500 ms. |
| LED meter | The LEDs show the gain reduction (GR): how many dB the compressor reduces the sound now. |

### OPTO-2 Warm Compressor makes the level even

This compressor works slowly and smoothly, like an optical studio compressor. It makes quiet and loud words closer in level. After a short peak it recovers fast. After a long loud passage it recovers slowly, so the sound does not pump.

| Control | What it does |
|---|---|
| GAIN REDUCTION meter | The needle shows how many dB the compressor reduces the sound now. |
| THRESHOLD | The compressor works on sound above this level, from −40 to 0 dB. |
| RATIO | The ratio sets how strongly it compresses, from 1:1 to 6:1. 2 to 3 sounds natural. |
| KNEE | The knee sets how gradually the compression starts around the threshold, from 0 to 24 dB. A larger value sounds softer. |
| OUTPUT | Output adds level after the compression, from 0 to 18 dB. Use it to make the voice louder. |
| ATTACK | Attack sets how fast the compressor reacts, from 1 to 100 ms. |
| RELEASE | Release sets how fast it recovers after a short peak, from 30 to 500 ms. |
| MEMORY | Memory sets how slowly it recovers after a long loud passage, from 300 to 3000 ms. |

### TUBE-12 Tube Saturation makes the voice warmer

Saturation adds soft harmonics, like an analog tube amplifier. The two tubes glow more when the drive is higher.

| Control | What it does |
|---|---|
| DRIVE | Drive sets the amount of saturation, from 0 to 12 dB. 2 to 4 dB adds warmth. High values sound rough. |
| ASYMMETRY | Asymmetry adds even harmonics, from 0 to 0.5. Even harmonics sound warm and round. |

### EQ-3 Equalizer adjusts the tone of the voice gently

EQ-3 has three bands. Each band turns its part of the sound up or down by at most 6 dB, so EQ-3 cannot make the voice boomy or harsh. All knobs at 0 dB do not change the sound.

| Control | What it does |
|---|---|
| LOW · 100 Hz | A soft low shelf. Turn it up for a fuller voice, or down for a voice that sounds boomy or too close. |
| MID · 1.2 kHz | A wide bell that covers about two octaves. Turn it up for a voice that comes forward, or down for a softer, less nasal voice. |
| HIGH · 8 kHz | A soft high shelf. Turn it up for more air and clarity, or down for a darker, smoother voice. |

The bands have long, soft slopes, so a change sounds like a small turn of the tone, not like a filter. EQ-3 comes after TUBE-12 and before LIM-1, so the limiter still keeps the peaks under the ceiling after a boost. The built-in presets set EQ-3 too.

### LIM-1 Limiter makes sure that the sound never distorts

The limiter is the last safety step. No sample of the output goes above the ceiling.

| Control | What it does |
|---|---|
| CEILING | The ceiling is the highest level that can go out, from −6 to 0 dBFS. −1 dBFS gives a small safety margin. |
| RELEASE | Release sets how fast the limiter lets go after a peak, from 10 to 300 ms. |
| LED meter | The LEDs show how many dB the limiter reduces the sound now. Most of the time they should be off or show only 1 to 2 dB. |

### OUT-1 Output Stage sets the final volume of the call

| Control | What it does |
|---|---|
| OUTPUT meter | The meter shows the peak level that goes to the call, in dBFS. A small red triangle on the scale shows the limiter ceiling. The needle stops at that triangle. |
| Output device | The field shows the "Live Audio Rack" microphone. The lock shows that the output cannot change: the processed voice always goes to this microphone. |
| VOLUME | Volume is the very last step, from −30 to 0 dB. 0 dB sends the limiter's level as it is. Turn it left to send less. It cannot go above 0 dB, because a boost after the limiter would push the peaks over the ceiling. To make the voice louder, turn up OUTPUT on OPTO-2. |

## The menu bar icon controls the app when the window is closed

When you close the rack window, the sound still goes to the call. Click the microphone icon in the menu bar for these commands:

| Command | What it does |
|---|---|
| Open Rack… | The command opens the rack window again. |
| Start Recording / Stop Recording | The command starts or stops the recording. While it records, the menu bar shows the time, for example `● 01:23`. |
| Processing On (Meet audio) | The command switches between the processed and the raw voice in the call. |
| Open Recordings Folder | The command opens the recordings folder. |
| Edit Settings File… | The command opens the settings file in TextEdit. |
| Reload Settings | The command restarts the audio with the settings in the file. Use it after you edit the file or connect an audio interface. |
| Quit Live Audio Rack | The command stops the app. The "Live Audio Rack" microphone then sends silence. |

The app writes a log to `~/Library/Logs/LiveAudioRack.log`.

## You can change all settings in one text file

The app saves every knob position to `~/.config/live-audio/config.toml`. You can also edit the file by hand. These are the device and recording settings:

| Setting | Default | What it means |
|---|---|---|
| `devices.input` | empty | The name of the input device, or a part of the name. Empty means the system default microphone. |
| `devices.input_channel` | `1` | The input channel that has the microphone. |
| `devices.live_output` | `true` | `true` sends the processed voice to the "Live Audio Rack" microphone. `false` only records. |
| `devices.buffer_frames` | `256` | The audio buffer size. Smaller is faster but needs more processor time. The app uses the device's own size if the device does not accept this one. |
| `devices.latency_ms` | `10` | The extra safety buffer before the output, in milliseconds. Raise it if you hear clicks. |
| `devices.monitor` | empty | The device where SP-1 plays the sample. Empty means the system default output. |
| `recording.directory` | `~/Music/Live Audio Rack` | The folder for recordings. |

The knob values are under `[processing]`. When the app saves the file, comments that you wrote in the file are lost.

## A command line tool is included for scripts and tests

A command line tool is inside the app: `/Applications/Live Audio Rack.app/Contents/MacOS/live-audio`.

```bash
live-audio list                        # show the audio devices
live-audio run                         # process live and show a level meter
live-audio run --record                # process live and record
live-audio run --record --no-output    # record without sending to the microphone
live-audio process my_raw.wav          # process an old raw recording with the current settings
live-audio config init                 # write a settings file with the default values
live-audio config show                 # show the settings in use
```

`process` is useful to try new settings on an earlier raw recording.

## Fix common problems with these steps

| Problem | What to do |
|---|---|
| The "Live Audio Rack" microphone does not show in the call app. | Restart the call app. If it still does not show, open the installer again. |
| The rack shows the error "the Live Audio Rack driver is not installed". | Open the installer again. It installs the driver. |
| The INPUT meter does not move. | Select the correct microphone and channel under the INPUT meter. Check that the app has microphone access in **System Settings → Privacy & Security → Microphone**. |
| You unplugged and plugged in an audio interface. | Select **Reload Settings** in the menu bar. |
| The call hears clicks. | Raise `devices.latency_ms` to 20 in the settings file and select **Reload Settings**. |
| Mac audio stops working after the install. | Uninstall Live Audio Rack with the command in "Uninstall Live Audio Rack". Then report the problem as a GitHub issue and add the log. |

## How it works

- The app is written in Rust. It uses Core Audio, the macOS audio system, directly and through the `cpal` library.
- The driver in `driver/` is a small Core Audio plug-in in C. It creates two devices that share one buffer: the visible "Live Audio Rack" microphone and a hidden output that only the app writes to. The design is in `docs/driver-study.md`.
- The audio processing never allocates memory, waits for a lock or touches the disk. A separate thread writes the recordings.
- The input device and the driver run on different clocks and often at different sample rates. A resampler converts the rate and adjusts itself a little all the time, so the buffer never runs empty or full.
- The recordings are 32-bit float WAV files at the sample rate of the input device. The raw and the processed track are aligned to the sample.
- The rack window is HTML in `ui/rack.html`, shown in a macOS web view. When it is open, it uses about 40 MB of memory and about 10 % of one processor core.

## Known limits

- Call apps have their own noise suppression and level control. They can change the processed voice a little. In Google Meet and Zoom you can turn these off in the audio settings.
- The app processes one input channel and sends mono audio. A stereo microphone is used as one channel.

## Develop and test

```bash
cargo test                                         # run the unit tests
cargo run --release --example driver_loopback      # check the installed driver with a test tone
./scripts/build-driver.sh && sudo ./scripts/install-driver.sh   # rebuild only the driver
./scripts/bundle.sh --install                      # rebuild only the app
```

### Release a new version

1. Change `version` in `Cargo.toml`, for example to `0.2.0`, and commit the change.
2. Tag the commit and push the tag: `git tag v0.2.0 && git push origin v0.2.0`.
3. The GitHub Actions workflow `Release` builds the installer for Apple Silicon and Intel, signs it with the Developer ID certificates, has Apple notarize it, and attaches it to the release.

To build an unsigned test installer on your own Mac, run `./scripts/make-pkg.sh`. The script lists the variables that a signed build needs.

Bug reports and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first.

## License

Live Audio Rack is source-available software under the [PolyForm Shield License 1.0.0](LICENSE). Copyright (c) 2026 Just Another Lemon.

The license allows these things:

- You can download, install and use the app for free, also at work and in paid client calls.
- You can read the code, build it from source and change it for your own use.

The license does not allow this:

- You must not sell or give away the app, a changed copy of it or parts of its code as a product that competes with Live Audio Rack. Only Just Another Lemon sells the app.

Ask Just Another Lemon if you want to use the code in some other way.

The app uses open source libraries with the MIT, Apache 2.0 and BSD licenses. Their licenses stay in effect for their own code.
