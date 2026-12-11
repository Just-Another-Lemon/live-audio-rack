# Contributing to Live Audio Rack

Bug reports, ideas and pull requests are welcome. Live Audio Rack is source-available under the [PolyForm Shield License 1.0.0](LICENSE), so read the license before you send code.

## Report a bug or suggest a feature

Open an [issue](https://github.com/Just-Another-Lemon/live-audio-rack/issues/new/choose) and choose the correct form. For a bug, add the end of the log file `~/Library/Logs/LiveAudioRack.log`.

## Send a pull request

1. Build the app from source with the steps in the [README](README.md#you-can-also-build-live-audio-rack-from-source).
2. Make one change in each pull request.
3. Run `cargo test` and test the change in the app.
4. Do not allocate memory, wait for a lock or touch the disk in the audio thread. The audio then stays free of clicks.
5. Update the README if the change adds or changes a control or a setting.

When you send a pull request, you agree that Just Another Lemon can use your change under the license of the project.
