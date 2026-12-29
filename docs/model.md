# The model

No waveform is drawn and no sample is used: sound is what leaves the simulated pipes and surfaces. The whole chain on one page: [pipeline.html](pipeline.html). Commands: [README](../README.md).

Speed: 2.2 to 3 s of computing per second of sound for a finished run on one core (Ryzen 9800X3D). The running engine uses a coarser grid, see below.

## Data

- `engines/*.json`: bore, stroke, rod, firing order, cam, valves, spark, intake, optional blower, exhaust as a free graph of pipes and nodes (`from` / `to`: `cyl:n`, a node name, `open:name`), positions of the sources. SI units; crank angles in degrees with 0 = firing top dead centre of the cylinder. `fastback` = blown V8 with one side stack; `bigblock_mufflers` = check engine with the data of a stock 7 l V8.
- `scenarios/*.json`: duration, start speed, tracks over time: `throttle`, `rpm` (= held by a dynamometer), `gear` with `gears` (car on its wheels), `starter`, `spark`, `fuel`, `brake`. Without `rpm` the engine speed is a result.

## Model

Time step 1/192000 s (halved when the Courant number passes 0.85), cells of 11 mm.

| Part | Equations | File |
|---|---|---|
| Pipes | 1D Euler equations with variable area; finite volumes, MUSCL-Hancock, van Leer limiter, HLLC. Pressure waves steepen and reflect by themselves | `gas.rs` |
| Pipe losses | wall friction, wall heat by the Reynolds analogy, wall temperature from the heat balance; oscillating boundary layer (Kirchhoff, grows with the root of the frequency) from four relaxations | `gas.rs` |
| Pipe ends | valve, throttle: isentropic nozzle with choking, matched to the outgoing wave. Joints: small volumes. Open end: resistance and inertance in parallel (Levine-Schwinger at low frequency) | `gas.rs` |
| Silencer | perforated tube: each cell breathes through a flow resistance into packing | `gas.rs` |
| Cylinder | mass, energy, air, fuel; heat capacity rising with temperature; Wiebe burning; Woschni wall heat; blow-by | `engine.rs` |
| Irregularity | burn time and amount vary per cycle, more with much residual gas; misfire above a residual limit that falls with manifold pressure; fixed differences between cylinders | `engine.rs` |
| After-fire | unburnt mixture in the exhaust ignites by itself (Arrhenius), from a glowing spot or from a flame that travels | `gas.rs` |
| Roots blower | six pockets with volume, inlet and outlet ports and leakage; the whine at the intake is their back-flow | `engine.rs` |
| Uneven burning | `spark.partial`: in a diluted charge (much residual gas) the flame goes out early by a random amount: burnt share 1 - partial x (residual / 0.2)^2 x abs(gauss) | `engine.rs` |
| Bends and joints | `exhaust.scatter`: above 0.35 c / D (below the first cross mode) a front leaves the mouth as 220 random echoes dying away in that time, with 64 % of its energy | `engine.rs` |
| Crank | gas torque, friction (rising with speed), blower torque, flywheel; car mass, gears and clutch; idle air trim; choke while cranking | `engine.rs` |
| Starter | solenoid plunger; series motor; reduction gear; one-way clutch (spring that only pushes); pinion on the ring gear: stiff teeth with play, one or two pairs, faces off by errors that grow with load, worn places on the ring. Motor, pinion and crank move by these forces; some cylinders leak more at cranking speed | `starter.rs` |
| Starter's metal | 40 modes of motor, gear and bell housing; 40 of floor, tunnel and firewall; the teeth also drive the block | `engine.rs` |
| Turbulence | random forces on the gas at valves, throttle and bends, scaled with the dynamic pressure, bandwidth by Strouhal number; jet noise at the mouth, power as U^3 M^3 | `engine.rs`, `noise.rs` |
| Engine on its mounts | roll and heave of a 300 kg block, reaction of gas and piston inertia; rubber that stiffens with frequency; force into the frame | `body.rs` |
| Exhaust pipe | gas force on the bend, pipe on sprung brackets, bracket force into the body; a loose shield that lifts off and knocks | `body.rs` |
| Sheet metal | 26 modes each for floor with firewall (34-700 Hz) and hood, doors, roof (42-900 Hz) | `body.rs` |
| Block | 44 modes, driven by gas force, piston slap (piston moves in its clearance), valve seating with the cam's closing speed, chain, blower gears, starter teeth | `mech.rs` |
| Rooms | mirror images in two frequency bands: engine bay (open below, gaps in the hood, firewall), cabin (side windows down, resonance of the windows, seats swallow treble), street (two rough house fronts, 8 and 10 m from the car's middle) | `listen.rs` |
| Listener | two ears 18 cm apart; monopole from the change of volume flow, distance, delay, low pass of an opening seen from the side, ground reflection, air absorption | `listen.rs` |

Outputs: every source on its own channel (`render --channels`), grouped into the stems exhaust, intake (with blower and belt), engine block (`mech`) and bodywork (`body`).

## Running engine

`src/live.rs` holds two parts that need nothing from each other while they run: `Motor` (gas, cylinders, crank) and `Metal` (metal parts, output filter, packing). The metal parts do not act back on the engine.

| | Grid | Work | Against a finished run |
|---|---|---|---|
| Fine (program) | 22 mm, 96 kHz | about 0.7 s per second, two threads | torque and speeds within 1 %; octave around 4 kHz 3 to 7 dB low at idle and mid speed, 1 dB at high speed |
| Light (browser) | 35 mm, 48 kHz | about 0.6 s per second, one thread | 1.5 to 5 dB less from 1.5 to 6 kHz, below that within 1 dB |

- Program: `src/stream.rs`, `src/server.rs`. One endless binary answer (engine data, 60 states per second of watching, 48 kHz per source). The page reports what it has played, the simulator stays about 0.15 s ahead. One running engine at a time.
- Browser: `src/wasm.rs` with `web/engine-worker.js`, the same messages from a background thread. No glue library.
- `web/`: `link.js` (program or worker), `live.js` (messages, controls), `scene.js` (WebGL 2), `sound.js` (its playing position is the clock of the picture), `panel.js` (dials, data).
- Exhaust walls warm up 8 times as fast as in life.
- Drawn, not calculated: the ways of the pipes (`view` in `engines/*.json`; their true lengths are in the data) and the outline of the car. Exaggerated: rocking of the engine 8 x, gap of the shield 40 x, swelling of the pipes. The waves leave each source evenly to all sides, with the ground's reflection, without the car's body or houses in the way; what you hear has them.

## Checks (`tests/physics.rs`)

| Check | Result |
|---|---|
| Closed-open pipe, first three modes | within 0.1 % of theory with end correction |
| Reflection at the open end, 500 / 1000 Hz | 0.94 / 0.79 (theory 0.94 / 0.77) |
| Shock tube (Sod) | plateaus within 1-2 %, error falls with the grid |
| Damping by the boundary layer, 204 / 1018 Hz | -10 % / +17 % against Kirchhoff |
| Compression without valves | 19.351 (theory 19.351) |
| Balance of the whole engine over 0.5 s | mass 6e-8, energy 1e-8 of the turnover |
| One bank firing evenly / cross-plane | half orders 33 dB below / 4 dB above the firing orders |
| Grid 11 mm against 5.5 mm and half the time step | 0.2 dB in the third octaves that carry the sound (up to 2 kHz) |

| Engine rolling on its mounts | 7.57 Hz (springs alone 8.04); at 60 Hz 2 % of the torque passes through the springs |
| Box room, sides 2 and 1.1 m | 86.6 / 157.4 Hz (theory 86.5 / 157.3) |

## Comparison with recordings

Third-octave levels after removing the difference in loudness; other car, microphone and place each time, so this shows the kind of sound, not a match. The free constants were set while looking at such spectra.

"First" = the first version: block and pipes in open air, ground only.

| Simulation | Recording | Mean difference (largest), now | First |
|---|---|---|---|
| check engine at idle, 0.06-5 kHz | 1967 big-block | 4.6 (11) dB | 9.0 (18) dB |
| check engine held at 1750 rpm, 0.06-5 kHz | 1967 big-block | 2.8 (13) dB | 8.1 (19) dB |
| fastback at idle in the street, 0.06-5 kHz | 1967 big-block | 5.7 (13) dB | 7.1 (21) dB |
| fastback, full throttle in the street, 0.06-5 kHz | 4.7 l V8 with sports silencer | 2.5 (9) dB | 2.5 (7) dB |
| the same, 0.2-5 kHz | the same | 2.2 (9) dB | 1.5 (4) dB |

The first version sounded too high-pitched and dry. Causes: block noise reached the listener without an engine bay (idle 1-5 kHz 12 dB too strong), ground echo cancelling around 110 Hz at the listening place, nothing that shakes at low frequency, equal front pipes. Share below 150 Hz of the full-throttle run: first -14.1 dB, street -11.6, driver's seat -3.1, recording -12.4.

## Limits

- Not derived but chosen: strength of the turbulence and jet noise, modes and radiating areas of the block, forces of chain, gears and belt, scatter between cycles. They have plausible sizes and were set by comparing spectra; the levels of the block are the least certain part.
- Sound from the engine bay is calculated only for the 40 ms of the bay's own response: listeners beyond about 14 m get nothing of the block, nearer ones lose echoes. Only the starter's sound is calculated in full (`listen.rs`), so that the running engine's loops stay as they are.
- The starter's ways to the listener (`place.starter.gain`, `cabin_gain`, `body_gain`) are set, not derived: about as loud as the idle or a little louder, in the seat and beside the car.
- One dimension: no bends, no cross modes (above about 4 kHz in the stack), no vibrating pipe walls, no turbocharger. Species mix only along the pipe.
- After-fire: self-ignition slowed to 2 % of the rate for undiluted mixture, otherwise everything burns at the valve and nothing cracks.
- Rooms are boxes and flat fronts; modes and radiating areas of the sheet metal, the share of force that reaches it (15 %) and the looseness of the shield are chosen. Air cleaner of the check engine missing.
- The same cabin and engine bay (the fastback's) are used for every engine.

## The raw engine against a recording

`fastback_raw` came from the question why the first engine sounded nothing like a real one. Against the 1967 big-block at idle (25-400 Hz unless named):

| | Recording | `fastback` | `fastback_raw` |
|---|---|---|---|
| Swing between loud and quiet | 11 dB | 3 dB | about 14 dB |
| Difference from burst to burst | 1.9 dB | 1.1 dB | about 2.4 dB |
| Treble of a firing (4-9 kHz) lasts | 5.9 ms | below 1 ms | 4 ms |

What it took: a pipe for each bank (both banks into one stack iron out the cross-plane beat), twice the air at idle with the spark at 2 degrees and an exhaust valve that opens earlier (blows about 15 dB stronger), uneven burning, scattering in bends, more noise at the valves. Set by comparing: `spark.partial`, `exhaust.scatter`, `noise`, `idle_area`.

In the driver's seat a pipe is also heard through floor and tunnel (`place.<mouth>.floor`), otherwise everything comes in at the window beside the driver and the sound leans to the left; `cabin_gain` sets the way through the windows. Both are chosen.

Since 2026-12-28 its pipes follow the car's 3D model: both end below the right sill, 2.7 and 2.2 m from the collectors, 65 mm inside, each with a small straight-through silencer (perforated pipe in 118 mm of packing, 0.48 m). The table above was measured before that, with a tall stack on the left and a pipe to the rear, both without silencers. The car's body does not shade the pipes for a listener on the left; `gain` 0.7 for both is chosen.

`ear.rs`: a loud engine played quietly loses its bass; `heard` keeps the loudness of every band (ISO 226:2003). Only for the `inside` loops, if the engine has `loops.inside_range`.

### What the shots taught the engine (2026-12-28)

| | What | Result |
|---|---|---|
| `mech.hard` (0 = off) | valves, springs and piston skirts as 96 small hard tones from 1.8 kHz up that die within about 1 ms, struck for 0.04 ms at a time, no two blows alike | idle beside the car, share of the sound at 4-8 / 8-16 kHz: -46 / -53 dB before, -42 / -44 dB with it, recording -34 / -35 dB. At full throttle the exhaust covers it |
| place `blur` | street with ledges and posts whose late echoes blur (`places.rs`) | tone and level nearly the same (within 1 dB); only the end of a rev or bang differs |
| Page: recorder that clips | fixed level per place instead of a soft leveller | louder and rougher at full throttle, idle quieter against it |
| Steepening of the pulses in the air | not built in: 50 Pa at 1 m shift a front by about 0.005 ms over 3 m | not audible |

The muscle fastback uses all of it on the page. Its loops for the game are two dry recordings (`loops.mics`, below). `loops.record` and `loops.blur` do the same as the page for the three-place loops of an engine that has them.

### From raw to muscle (`engines/fastback_muscle.json`, 2026-12-28)

The raw engine sounded broken. One change at a time at 850 rpm, beside the car ("random" = how much the firings of the same cylinder differ, "pattern" = regular difference between the cylinders, the V8 rumble):

| Raw engine with | Random | Pattern | Weak firings | Torque |
|---|---|---|---|---|
| nothing changed | 2.7 dB | 1.0 dB | 10 % | 31 Nm |
| `spark.partial` 0 | 0.3 | 2.2 | 0 | 94 |
| spark, scatter, noise, tolerance, cam one by one | 2.6-3.2 | 0.9-1.4 | 8-14 % | 31-53 |

Uneven burning alone makes it stumble; the loose shield makes 10 to 14 dB of the rattle from 1 to 4 kHz (about 600 knocks in 6 s). So: `partial` 0.4 (the user's choice; 0.2 measured 1 % weak firings, 0.4 about 6 %), shield fixed (`loose_preload`), the first engine's cam, spark at 3 degrees, less idle air.

New, `noise.lip`: the flow tears off the sharp edge of the pipe, power as U^3 M^3 like the jet but at a Strouhal number of its 3.5 mm edge, weaker above 70 m/s; strength, edge and that limit are chosen. It gives the exhaust the treble that comes and goes with every firing at idle.

**Noise against pulses.** The first version sounded like a fan at speed: its treble was noise. Measured as the part of the sound that does not come back after one engine cycle, at 4500 rpm and full throttle (dB, noise against pulses):

| | 250-500 | 500-1000 | 1-2 kHz | 2-4 kHz |
|---|---|---|---|---|
| Two recorded V8s | -14, -13 | -8, -6 | -1, 1 | 2, 3 |
| first version | -7 | 0 | 3 | 3 |
| now | -17 | -9 | 0 | 2 |

The silencers' fresh packing took the edges off the pulses (nothing left above 1 kHz: -32 dB) and noise had to replace them. Now the packing is old and baked (flow resistance 20 rho c instead of 2: +13 dB at 1-2 kHz), and pipe, valve and jet noise are 4 to 10 times weaker. `scatter` is off: it turned every bang at the limiter into 15 ms of noise. Fewer hot spots and a slower flame make bangs softer (peak 124 instead of 132 dB).

## Loops for games

With `loops.mics` in the engine file (muscle fastback) `engine_sim loops` writes two dry sets instead of the three below: `bay`, a microphone over the engine with the hood open (`Place::Hood`, everything but the exhaust), and `exhaust`, one at the tail pipes in the free field. The game works out body, road and cabin itself. `loops.speeds` lists the speeds (else twelve); neighbours up to 1.65 apart blend well.

**Compression** (`loops.press`; 2026-12-29). At its microphone the exhaust goes from 95 dB (idle) to 123 dB with peaks at 136. A recorder full at 113 dB (`record` of a microphone, still possible) made a square wave of it: peaks 2 dB above the level instead of 14, and at 118 dB hardly better. Scaling to the highest peak instead leaves everything else faint. Now in two parts:
- **Levels:** above `above` dB only 1/`ratio` of the rest is played (97 dB, 1.75 : 1; idle to full throttle 17 dB instead of 28). A loop is steady, so this is one number per loop: the files stay as they are, the table keeps the true levels, and `PRESS` tells the game what to do with them.
- **Peaks:** a limiter that looks `look` seconds ahead (3 ms) lets the volume dip smoothly around a peak. The ceiling is the same for all loops as they are played, `crest` dB above the loudest (`top` dB). Only full throttle reaches it, up to 2200 rpm by 2 dB at most without any change of tone. At 3300 and 5400 rpm peaks come from 11.8 and 13.6 down to 7.8 and 8.6 dB above the level; the tone changes by up to 0.7 dB per octave from 250 Hz up, 1.4 dB below.

Tried and dropped: turning the phases (all-pass filters, as radio stations do) lowers these peaks by at most 2 dB and raises them at other speeds.

`engine_sim loops` writes three sets: `inside` (driver's seat, two ears), `near` (3.3 m beside the car in the street), `far` (15 m behind it), one ear each. Each set: 12 speeds (850-6800 rpm) unless `loops.speeds` says otherwise, off and on the throttle, stop, and a start in pieces (`starter_set.rs`): `crank` (spin-up, then a loop over 5 engine cycles for as long as the key is held), `crank_out` (given up), `catch` (engine, from the first firing to idle) with `release` (the starter letting go); 48 kHz. The three starter files of a place share one scale; what lies below 26 Hz is taken out of them. `engine_loops.gd` holds the real level at the listening place and the level of the file per loop, the loop points of `crank`, and A-weighted levels of cranking and idle (the idle loop weighed at the rate it is played).

Every loop has 3072 samples per engine cycle whatever its speed, so one playback rate (`rpm / 120 x 3072 / 48000`) turns all of them together with the crank. Each is turned to the crank angle that fits its neighbours best, otherwise they partly cancel while blended (up to 7 dB; now 2). Pipes are at normal driving temperature: after a long run at full throttle they are hotter and sound up to 10 dB brighter.

## Sources

Toro, Riemann Solvers and Numerical Methods for Fluid Dynamics (HLLC, MUSCL-Hancock, Sod test); Heywood, Internal Combustion Engine Fundamentals (Wiebe, Woschni, valve flow, friction); Levine and Schwinger 1948 (open pipe); Munjal, Acoustics of Ducts and Mufflers (perforated liners, wall losses); Lighthill (jet noise); engine data: usual values of 1960s American V8s, no brand's drawing.

## Environments (`places.rs`, `blow.rs`, `environments/*.json`)

A place is a box whose sides may be missing (`null`) or open (0), plus small things that throw sound back. Coordinates as for the car: x right, y up, z back.

| Entry | Meaning |
|---|---|
| `box` | from and to in x, y, z (m); `null` = no wall there |
| `low`, `high` | share of the pressure each side throws back below and above 500 Hz: x-, x+, y-, y+, z-, z+; at most 0.97; a minus sign = an opening |
| `rough`, `mirror` | rough walls: mean delay (s) of the wash behind an echo, and the share that stays a mirror image |
| `things` | `bush`, `ledge` or `post`: number per m2 (`per_m2`) or per metre along the walls (`per_m`), `reach`, `size`, `height`, share thrown back (`back`) |
| `source`, `ear`, `secs`, `view` | where the page starts, length of the sound, distance of the camera and size of the drawn ground |

- **Pulse and falling things:** every mirror image is one arrival; rough walls add a dense random wash with the energy the image lost. Small things send on size / 2 of what reaches them, spread over their depth. Air absorbs treble along the way.
- **Bullets:** shock front after Whitham from speed, calibre, length and distance; mirror images of the whole path; each small thing is hit when the front reaches it. The noise of the stirred air: faster than sound from the power of the drag; slower, from the trembling of the air's force on the bullet (dipole, 6th power of the speed; its size, 1 % of dynamic pressure x cross-section, is an estimate, no measurement found). They need a place open at both ends.
- **Falling things:** rigid body with its vibration modes (thin shells, calculated beforehand by `tools/things.py`) against rough ground; only the first blow. The page draws the slow modes, enlarged.
- Not in it: sound bending around edges, shadows, more than one bounce among the small things, wind. The page's cabin and engine bay use the walls of the engine's model, but a source inside instead of the ways in through windows, roof and firewall. Chosen by ear, not derived: `rough`, `mirror`, `back`, share of the drag that becomes noise.

## Shots (`shot.rs`, `guns/*.json`)

One gas flow from the breech to 1.1 m beyond the muzzle: layers of gas that move along (Lagrange) in a tube that widens into a sphere (`fire`). Shocks by artificial viscosity. A shot takes about 0.3 s to calculate.

| Part | How |
|---|---|
| Powder | burns the faster the higher the pressure (power 0.85); gas with room for its molecules (Noble, Abel); heat into the steel |
| Charge | one heavy wall between gas and air, held back until 3 MPa, then friction; once out, the gas streams past it |
| Air before it | part of the same flow: leaves as a small wave of its own before the bang |
| Blast | what the flow gives 0.6 m from the muzzle, with suction phase and second shock; a share of the gas (`flash`) burns on in the air within about 1 ms |
| Direction | Fansler's law for guns: pressure and length grow towards the front (11 dB between front and side, 18 between front and back); below 220 Hz the same all around |
| Way to the ear | fronts steepen and waves grow longer with their own pressure (weak shocks), then the mirror images, bushes and fronts of the place, each with the blast of its direction |
| Jet | noise of the outflowing gas (1 / 300 of its power) |
| Pellets | their shocks while faster than sound (a few metres for buckshot) |
| Late echoes | what bushes, ledges and posts throw back meets more things on its way: the later, the larger the share that arrives blurred and duller (time constant 0.07 s in a street, 0.12 s in the open, chosen by the ear's complaint about crackling, not measured) |

Sawn-off 12 gauge, 305 mm, 34.5 g: 70 MPa, 356 m/s, 13 MPa behind the charge as it leaves; 159 dB at the shooter's ear, 165 beside the muzzle at 1 m, 142 at 10 m. Long barrel (660 mm): about 400 m/s and 4 dB quieter. Tone against recordings of shotguns: within about 5 dB from 60 Hz to 16 kHz; recordings are far more evened out in loudness.

### The metal (`steel.rs`)

Times count from the moment the sear lets the hammer go; the primer follows after 3.2 ms.

| Part | How |
|---|---|
| Bending | stock, action and barrels as a free beam of 30 pieces (Timoshenko), up and sideways; sound of a swinging rod in air |
| Stretching | the same beam lengthwise |
| Walls | the barrel goes oval, 8 shapes along its length |
| What drives it | hammer (0.4 J; steel on steel touches for 0.04 ms, corners one after the other, then ever lower bounces; softer on a fresh primer), breech pressure above the middle of the gun, the charge in a bent bore, gas in a bent and oval pipe, the wad scraping over a rough skin |
| Recoil | the whole gun thrown back, as a dipole |
| Solid parts | hammer, frame, bolt, triggers: 120 tones close together from 2 to 20 kHz that die within 1 to 2 ms, every third (pins, springs) rings on softly; driven by the hammer, the bolt, and three small masses with play that hit their stops |
| Hands | hold the gun: slow swings are damped strongly (`hand`) |

At 1 m from a shotgun's shot: metal 114 dB, jet 150 dB, blast 165 dB beside the muzzle. The hammer on an empty shell gives about 110 dB. Compared with recordings of a pistol fired empty: centre of the energy near 10 kHz in both, 20 dB down after 3 to 5 ms (recordings 4 to 11 ms). Bore roughness, bend and ovality at normal values change the metal's sound by less than about 1 dB.

Chosen, not derived: burning speed and starting room (set for the pressure and speed of ordinary 00 buck), `flash`, share of the jet that becomes noise, damping of the metal, length of the hammer's blow, mass, play and tones of the loose parts. No measurement of a real gun's metal was at hand to check these. Not in it: the primer's own crack, the wad's flight, the shadow of the shooter's head and body.

### Revolver and M16 (`guns/revolver.json`, `guns/m16.json`, `action.rs`)

| | Revolver .38, 4 inch | M16A1 |
|---|---|---|
| Bullet | 10.2 g, 244 m/s | 3.6 g, 956 m/s |
| Greatest pressure | 87 MPa | 340 MPa |
| Blast 1 m beside the muzzle | 154 dB | 164 dB |
| Special | gas from the 0.15 mm gap at the cylinder: a second small blast beside the hand, about 158 dB at 1 m | coated powder that starts slowly; bullet crack thrown back by what stands along its way |

The gap's gas goes out as hot gas that needs room (`monopole`), then loses strength as a strong wave does. The M16's bolt is a sum of its own: gas through port and tube into the carrier, spring, end stop, home again after 78 ms (about 770 rounds a minute); every blow goes into bending, stretching and loose parts of the rifle, and the used gas escapes at the bolt. Chosen, not derived: burning speeds and coating (set for speed and pressure), losses in the gas tube, bounce at the end stop. Not in it: the slots of the flash hider, the case thrown out, the free play of the cylinder.

### Shots for games

`engine_sim shots recipe.json --out dir` writes the files a recipe lists: 48 kHz, one channel. The recipe belongs to the game that uses the sounds, not here.

```json
{"level": 103, "files": [
  {"file": "rifle_near", "gun": "m16", "place": "desert", "secs": 2.4},
  {"file": "rifle_far", "gun": "m16", "place": "desert", "ear": [52, 0.15, -30], "set": {"gun.flash": 0.2}}
]}
```

| Key | Meaning |
|---|---|
| `gun`, `place` | name, or path of a .json file |
| `file` | name of the WAV, without ending; else `<gun>_<place>` |
| `from`, `ear` | muzzle in the place (else 0, 1.5, 0); ear counted from the muzzle (else the shooter's); metres |
| `secs` | longest length, else the place's own; the file ends when the sound is 66 dB down |
| `level` | dB at which the recorder is full (else 103); louder is cut off |
| `set` | any value of the gun or the place: `gun.<path>`, `place.<path>` |

Keys beside `files` count for all files. The same keys on the command line (`--level 110 --set gun.barrel=0.4`) beat the recipe; without a recipe they make one shot. The place `open` is bare ground: a shot without echo.

## Wind

`engine_sim air <recipe.json>` lets air flow around and through a car, `engine_sim wind <recipe.json>` makes loops for a game out of it. A recipe names a glTF model, extra bodies (a driver), the box of air, the cell size and the microphones; an example is in the game this was made for.

- **Flow and sound in one** (`src/air.rs`, `src/air.cl`): lattice Boltzmann, 19 directions, on the graphics card through OpenCL (part of the driver, looked up at run time). Flow and sound keep their true ratio of speeds, so the cabin resonates and eddies radiate without a separate acoustic model. Collision: BGK, recursively regularized to third order; eddies smaller than a cell act as viscosity (Smagorinsky, 0.12). Every cell a triangle touches is solid. The road moves with the wind. 20 cells at the edges fade into undisturbed air.
- **What the cells cannot carry:** an eddy needs about 8 cells. With 18 mm and 32 m/s that ends at 270 Hz. Above it the spectrum goes on with -5.5 dB per octave band, and the hiss swells with the measured speed of the air at the rear edge of the window. The slope is fitted: turbulence theory gives -4 for pressure on a wall, more for what an edge radiates; a recording in a car with open windows has -5 to -7.
- **Loops** are drawn from the spectra: the pressures at the ears are as random as plain noise (kurtosis 2.9 to 3.0). Below 160 Hz the whole cabin beats together (coherence between seats 0.7 to 0.9), above it the sound belongs to the windows.
- **Limits:** the cabin is rigid and tight, a real one gives way and leaks: its throbbing at 25 to 30 Hz comes out about 14 dB too strong. Air outside the car's box is even, without gusts. The body heard from outside is a microphone 1.85 m from its middle, not a far field.

Checks (`cargo test --release air -- --ignored`, needs a graphics card, under a minute): a wave runs through a duct at the speed of sound; a bar across the wind sheds vortices at 0.2 x speed / diameter.

## Tyres

`src/tyre.rs`: lugs and the grain of the road press on the tread as it rolls through the patch where it touches; the belt shakes, grooves and hollows shut in air and let it out, the wedge between tread and road amplifies like a horn. All of it repeats after whole turns, so it loops. Loops of all speeds have the same turns and samples: one playback rate keeps them in step.

The strengths of shaking and pumping are set so that a car with coarse tyres has about 80 dB(A) at 7.5 m at 80 km/h, a few dB above the usual figure for road tyres. The spectrum from 1 to 8 kHz follows recordings of passing cars within a few dB. Not in it: gravel, wet roads, the pitch of a worn or studded tread.
