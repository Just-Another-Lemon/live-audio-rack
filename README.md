# Live Audio Rack

Live Audio Rack makes your microphone sound like a studio voice in every video call on your Mac. It processes your voice live with a chain of compressors, tube saturation and a limiter. Then it sends the result to a new microphone called **Live Audio Rack**, which you select in Google Meet, Zoom, Teams or any other app. At the same time, it can record both the raw and the processed voice.

```
Your microphone ─→ Live Audio Rack ─┬─→ "Live Audio Rack" microphone ─→ Meet, Zoom, Teams…
                                    ├─→ raw.wav        (your voice as the microphone heard it)
                                    └─→ processed.wav  (your voice as the call heard it)
```

The controls look like a rack of vintage studio units. You turn the knobs and hear the change at once.

## Live Audio Rack solves the problem of thin and uneven call audio

A good microphone still sounds uneven in a video call. Quiet words get lost, loud words are too loud, and the voice sounds thin. Radio and podcast studios fix this with hardware compressors and limiters. Video call apps do not let you put such processing between your microphone and the call.

Live Audio Rack puts the processing there:

1. A fast compressor catches sudden loud peaks.
2. A slow, smooth compressor makes the level even.
3. Light tube saturation makes the voice warmer.
4. A limiter makes sure that the sound never distorts.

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

## Anyone with a Mac can install it, but you build it from source

There is no ready-made download yet. The install script builds the app and the driver on your own Mac. This takes one command and a few minutes. You need the Terminal app, but you do not need to know how to program.

### Check the requirements first

| Requirement | Why it is needed |
|---|---|
| macOS 13 Ventura or newer | The app uses macOS audio and window features from macOS 13. |
| Apple Silicon or Intel Mac | Both work. |
| Xcode Command Line Tools | They contain the compiler that builds the driver. Install them with `xcode-select --install`. |
| Rust | Rust builds the app. Install it from [rustup.rs](https://rustup.rs). |
| An administrator password | The driver goes to `/Library/Audio/Plug-Ins/HAL`, which needs admin rights. |
| About 2 GB of free disk space | Rust and the build files need this space. The number is an estimate. |

### Install Live Audio Rack with one command

1. Install the Xcode Command Line Tools if you do not have them. A window opens. Click **Install** and wait.

   ```bash
   xcode-select --install
   ```

2. Install Rust if you do not have it. Accept the default choices. Then open a new Terminal window.

   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

3. Download Live Audio Rack and go to its folder.

   ```bash
   git clone https://github.com/Just-Another-Lemon/live-audio-rack.git
   cd live-audio-rack
   ```

4. Run the install script. Do not do this during a call: all Mac audio stops for a few seconds when the driver installs. The script asks for your password.

   ```bash
   ./scripts/install.sh
   ```

5. The app starts by itself. Allow microphone access when macOS asks.
6. In the rack window, select your microphone under the **INPUT** meter. If you use an audio interface, also select the channel that your microphone is connected to.
7. In Google Meet, Zoom or another app, select the microphone **Live Audio Rack**.

The app is now in `~/Applications/Live Audio Rack.app`. A microphone icon in the menu bar shows that it runs.

### Update to a new version

Close Live Audio Rack from its menu bar icon. Then download the changes and run the install script again.

```bash
git pull
./scripts/install.sh
```

### Uninstall Live Audio Rack

The uninstall script removes the app and the driver. Your settings and recordings stay. All Mac audio stops for a few seconds.

```bash
./scripts/uninstall.sh
```

To also remove the settings, delete the folder `~/.config/live-audio`. Recordings are in `~/Music/Live Audio Rack`.

## The rack has eight units, from your microphone at the top to the call at the bottom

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

The install builds a command line tool too. It is inside the app: `~/Applications/Live Audio Rack.app/Contents/MacOS/live-audio`.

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
| The "Live Audio Rack" microphone does not show in the call app. | Restart the call app. If it still does not show, run `./scripts/install.sh` again. |
| The rack shows the error "the Live Audio Rack driver is not installed". | Run `./scripts/install.sh` again. The driver step needs your password. |
| The INPUT meter does not move. | Select the correct microphone and channel under the INPUT meter. Check that the app has microphone access in **System Settings → Privacy & Security → Microphone**. |
| You unplugged and plugged in an audio interface. | Select **Reload Settings** in the menu bar. |
| The call hears clicks. | Raise `devices.latency_ms` to 20 in the settings file and select **Reload Settings**. |
| Mac audio stops working after the install. | Run `./scripts/uninstall.sh`. Then report the problem as a GitHub issue and add the log. |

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
- The driver is signed only for your own Mac (ad hoc signing). This is why you build it yourself instead of downloading it.

## Develop and test

```bash
cargo test                                         # run the unit tests
cargo run --release --example driver_loopback      # check the installed driver with a test tone
./scripts/build-driver.sh && sudo ./scripts/install-driver.sh   # rebuild only the driver
./scripts/bundle.sh --install                      # rebuild only the app
```

Bug reports and pull requests are welcome.

## License

Live Audio Rack is free software under the [MIT License](LICENSE).
