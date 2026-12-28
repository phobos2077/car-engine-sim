# Engine simulator

Calculates the sound of a V8 from its physics. Gas flows through every pipe, eight cylinders burn, the crank turns, metal rings, and the sound travels to your ears. No samples and no drawn waveforms.

Start the engine, step on the throttle, and watch pressure waves run through the pipes in 3D. Slow time down to 1/500 to see them.

## Run it

Download the file for your system from the [Releases page](https://github.com/phobos2077/car-engine-sim/releases), unpack it, start `engine_sim`. It opens a page in your browser; the program only listens on your own computer. It needs a browser with WebGL 2 and, on PCs, a processor with AVX2 (most since 2015).

Controls: Start button, throttle slider or W, brake S, gears, time from real to 1/500. Every number of the engine can be changed while it runs.

There is also a [version that runs entirely in the browser](https://phobos2077.github.io/car-engine-sim/) (WebAssembly). It uses a coarser calculation by default, with less treble above 1.5 kHz.

## Engines

Choose one in the list of engines on the page:
- **Raw fastback** (default): 6.5 l V8 with a pipe for each bank, both ending below the right sill, and small straight-through silencers; a lumpy idle.
- Rusty fastback: the same engine with both banks blowing into one stack; even and tame.
- Check engine: stock 7 l V8 with silencers, for comparison with recordings.

## Environments

The page **Environments** (link at the top left) shows how sound travels in the places the simulator knows: open desert, a street between houses, a garage, the car's cabin, the engine bay, bare ground. Choose what makes the sound (a short pulse, a bullet flying past, a falling drum, pot or grenade, a shotgun), move it and the ear, change how much each wall throws back, and watch the waves in slow motion. The finished sound can be played with and without its echoes. Double click on the ground: the ear goes there.

Every environment is a small file in `environments/`: walls, how much they throw back, bushes or ledges. A new file there appears in the list.

The **guns** (sawn-off shotgun, .38 revolver, M16) are calculated from the primer on: the powder burns, pushes the charge and the air before it through the barrel, the gas bursts out and partly burns on. "At the gun" shows the barrel cut open; use 1/5000 of real time. Barrel, powder, charge and the flaws of the metal can be changed; hammer, metal, gas and blast can be heard alone, also with an empty shell. Their data is in `guns/`; more files there appear in the list of sources. Sounds play at a fixed recording level and what is louder clips, as in a real recording; "Normalize" scales to the loudest peak instead. `engine_sim shots` writes finished files for a game from a list of what it wants; "Export WAV" saves what Listen plays.

**Listening** on the engine page: "Recorder clips at" records at a fixed level and cuts off what is louder (unticked: loud moments are turned down softly), "Hard metal parts" lets valves and springs tick, "Blurred street echoes" adds ledges and posts to the street.

## Voice

The page **Voice** speaks vowels, consonants and simple words with a calculated body: lungs, windpipe, vocal folds that the breath sets swinging, soft throat, tongue, lips and nose, all in 3D. Hold a letter, write a word, let it say the Russian alphabet or sing (first song: the anthem of the Soviet Union), drag between the vowels, change pitch, breath and how tightly the folds close, or slow time down to 1/2000 to watch the folds clap and the waves leave the mouth. Man and woman are files in `voices/`. How it works: [docs/voice.md](docs/voice.md).

## Your own engine

`engine_sim export` writes the built-in engines, scenarios, environments, guns, voices and phrases as JSON files into folders of these names. Change or add files there and start the program from the same place. SI units; crank angles in degrees, 0 = firing top dead centre.

## Sound files

```
engine_sim render pull --place street --out pull   # WAV files: mix and single sources
engine_sim demo                                    # all scenarios and a page to listen, in out/listen
engine_sim loops --out my_game/audio               # loops at 12 speeds on and off throttle, starter, catch, stop, for games
engine_sim voice "MAMA ZIMA" --voice woman          # a human voice; Latin or Russian letters, as they sound
engine_sim phrase anthem_ussr --words text.txt      # a phrase or song; without words a song is sung on la
engine_sim help                                    # everything else
```

`loops` also writes the level of every loop as a GDScript table for Godot. All loops have 3072 samples per engine cycle, so one playback rate keeps them in step.

## Build

Rust, no other dependencies:

```
cargo build --release        # target/release/engine_sim
cargo test --release         # checks against theory, about 20 s
```

Browser version:

```
rustup target add wasm32-unknown-unknown
cargo rustc --release --lib --crate-type cdylib --target wasm32-unknown-unknown
target/release/engine_sim site site target/wasm32-unknown-unknown/release/engine_sim.wasm
```

Then put the folder `site` on any web server.

## How it works

[docs/model.md](docs/model.md) has equations, checks against theory, comparison with recordings and limits. [docs/pipeline.html](docs/pipeline.html) shows the whole chain on one page.

Not everything is derived: strength of turbulence, resonances of block and bodywork, and the scatter between cycles are plausible values, set by comparing spectra with recordings of real V8s.

## Licence

MIT
