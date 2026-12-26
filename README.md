# Kodon

Three electric pianos, physically modelled: no samples. A desktop app and a
VST3, CLAP, LV2 and Audio Unit plugin, built on
[Ichos](../Ichos) with a Vello front panel. The name is Greek for *bell*.

![The front panel](docs/panel.png)

| | What's modelled |
|---|---|
| **Tine** | A hammer striking a steel tine on a tone bar, swinging past a magnetic pickup. Soft notes are round and bell-like; hard ones bark. |
| **Reed** | A hammer striking a steel reed that swings through a charged plate. Mellow when soft, snarling when hard. |
| **Clav** | A tangent striking a string against an anvil, heard by two pickups, with the four tone tabs. |

Drag the pickup in the picture to voice it. After the instrument come a valve
preamp, four speakers, touch or wheel wah, phaser, chorus, stereo tremolo and
a room.

## Playing it

- MIDI keyboard, mouse (lower on a key is louder) or the computer keys
  `A W S E D F T G Y H U J K O L P ;`, with `Z` / `X` for octaves and the
  space bar for the sustain pedal
- Mod wheel adds tremolo, or opens the wah when it's set to *Wheel*
- Sustain pedal takes half-pedalling; aftertouch bends the Clav

## Building

```bash
cargo run --release                    # the desktop app
tools/bundle-macos.sh                  # target/bundle/Kodon.app
cargo ichos bundle kodon --release     # VST3, CLAP and AU, in target/bundled
cargo ichos bundle kodon --release --format lv2    # LV2
cargo test                             # sound, controls and presets
cargo run --release --example demo     # every preset to target/demo/*.wav
cargo run --release --example load     # how much CPU it needs
```

Ichos is expected beside this folder, at `../Ichos`. Building the Audio Unit
fetches the CLAP wrapper and Apple's AudioUnitSDK from GitHub.

## Where things are

- `src/dsp/beam.rs`, `bar.rs`: how tines and reeds bend, the hammer, the pickups
- `src/dsp/string.rs`: the Clav's strings
- `src/dsp/amp.rs`, `effects.rs`: tone tabs, preamp, speakers, wah, tremolo
- `src/ui/`: the panel; `mechanism.rs` draws the moving cutaway
- `presets/`: the factory presets
