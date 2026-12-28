# The voice

A human voice calculated from the body: lungs, windpipe, vocal folds, throat, mouth, nose. No recording is played and no pulse or filter is drawn; pitch, timbre and breath noise come out of the calculation. The page **Voice** shows it in 3D; `engine_sim voice "MAMA"` writes a WAV.

It uses the engine's way of working (one-dimensional pipes, boundary layer from four relaxations, turbulence by Strouhal number, data in JSON) with solvers of its own, because the waves in a throat are small enough to be linear, and its walls and its valve are soft.

## Model

192 000 steps per second (browser: 96 000), cells of 2 mm (4 mm). About 0.2 s of computing per second of sound.

| Part | How | File |
|---|---|---|
| Lungs | pressure given by the breathing muscles, follows orders within about 50 ms; airway resistance; air is used up and fetched again | `voice.rs` |
| Windpipe and bronchi | 15 generations after Weibel with their real lengths, widths and numbers, as one tube of changing width with the wall area of all branches | `tract.rs` |
| Throat and mouth | leapfrog for pressure and flow in cells of changing width; two dead ends beside the larynx (piriform fossae); the nose behind the soft palate | `tract.rs` |
| Soft walls | every cell has a wall with weight, stiffness and damping: 15.4 kg/m2, 380 kPa/m from Hanna et al. The shut throat then swings at about 200 Hz, as measured on people | `tract.rs` |
| Losses | friction and heat in the boundary layer (Kirchhoff), times 5 in the airways and 8 in the throat: real ones are several times those of a smooth pipe | `tract.rs` |
| Vocal folds | 2 folds x 12 slices x 3 masses (lower edge, upper edge, muscle), 72 in all. Tension runs along the slices as in a string, so the folds close like a zip. Impact, slime that is never the same twice, stiffening and damping that grow with the swing | `folds.rs` |
| Muscles of the larynx | stretch, thickness, tension from the activity of two muscles (Titze, Story 2002) and the measured stress of mucosa, ligament and muscle (Alzamendi et al. 2021) | `folds.rs` |
| Air in the glottis | Bernoulli with separation behind the narrowest place, inertia, friction between close walls; pushes on every slice | `folds.rs` |
| Hiss | force of the jet on what stands in its way, above a Reynolds number of 700; the same at the narrowest place of the mouth above 1500 | `voice.rs` |
| Lips, nostrils | resistance and inertance in parallel (Flanagan); from about 600 Hz up the head throws the sound forward; a share of what the walls do is heard through the skin | `voice.rs` |
| Consonants | a narrow place laid over the vowel's shape, down to nothing; behind it a jet that loses its speed (Bernoulli) and rubs in the slit, and hisses where it hits teeth or lips | `speech.rs`, `voice.rs` |
| Unrest | slow random twitches of the muscles, heartbeat | `voice.rs` |
| Pitch | a singer's way: the muscles are set for the wished pitch and corrected by what is heard, not before 0.1 s | `voice.rs` |

Nothing makes the folds swing except the breath. The man's voice starts between 120 and 200 Pa, the woman's between 300 and 350 Pa (people: roughly 200 to 400). More pressure is louder; folds that stay apart at the back sound softer and breathier (0.5 mm: 10 to 14 dB less); the woman's stay silent when pressed together by 0.1 mm at normal breath.

## Vowels

`voices/*.json` holds the width of throat and mouth at 44 places from glottis to lips. They began as the mean shape and the two modes of an adult's vowels from magnetic resonance pictures (Story 2005). The signs of the modes were lost in the source's print and follow from the smooth course. `examples/tune_voice.rs` then changes them as little as possible until the resonances are those of the reference (`wanted`). The woman's throat is 15 % shorter, most of it below the soft palate, her folds are shorter and thinner.

References: vowels held by voices of Qwen3-TTS (`tools/voice_refs.py`), compared by `tools/voice_compare.py`. Formants in Hz, reference / simulated:

| | Man F1 | F2 | F3 | Woman F1 | F2 | F3 |
|---|---|---|---|---|---|---|
| A | 732 / 743 | 1260 / 1278 | 2469 / 2511 | 953 / 806 | 1552 / 1310 | 3229 / 2965 |
| O | 436 / 453 | 787 / 769 | 2593 / 2677 | 445 / 505 | 950 / 848 | 3109 / 2996 |
| U | 350 / 364 | 697 / 720 | 2528 / not readable | 380 / 376 | 787 / 763 | 3371 / 2906 |
| E | 463 / 476 | 1748 / 1750 | 2504 / 2532 | 589 / 597 | 2366 / 2390 | 3042 / 3049 |
| I | 271 / 304 | 2170 / 2153 | 2714 / 2755 | 328 / 322 | 2831 / 2740 | 3631 / 3396 |

The woman's A was fitted between the reference's held and short vowels and to usual values, hence the distance. The reference itself scatters by 5 to 10 % between takes, and at a woman's pitch a formant can only be read to about half the pitch. Mean difference of the smoothed spectra from 100 Hz to 8 kHz: 4.6 to 6.5 dB for the man, 4.5 to 10.6 dB for the woman (largest: A, where the reference has more bass).

## Consonants

M N L R V Z ZH B D G, voiceless F S SH X (as in "loch") H P T K. Each is a few numbers under `consonants` in `voices/*.json`: place, opening left, length of the narrowing, soft palate, how far the folds part, how long. Places and lengths began as Story's fits to pictures of an adult's mouth (2005, table I); S, SH and K lie further back or move, after the comparison below. The vowel stays underneath: while the lips are shut the tongue is already on its way to the next vowel, and K and G shut further forward before I than before U.

- **M, N**: mouth shut, soft palate open; the sound leaves by the nose. Three hollows in the bone (`nose.sinuses`: hole, length, volume) swallow what lies between 400 and 1500 Hz, without them M and N sound like L. Nose and hollows are fitted to the hum of the reference, not measured on a person.
- **V, Z, L and others at the start of a word**: the folds close first, then the breath comes, and the sound is timed from the voice, about 0.1 s later. With the breath first VA begins as FA. V itself has only a weak hiss, 20 to 30 dB below the vowel.
- **B, D, G**: shut with the folds together. The throat gives way (`swell`), so the voice hums on until the pressures are equal.
- **P, T, K**: the folds part when the mouth is shut; the puff when it opens is the pressure behind it, nothing is added. On its way shut a stop is given no hiss, as none is heard in recordings.
- **CH (Ч), TS (Ц)**: the slit of the hiss is formed while the tongue still shuts the mouth, so the stop opens straight into it. After a vowel the slit is begun a little before the folds part; else a hole of 80 ms is heard.
- **S, SH, F, X**: folds apart, the breath hisses in the slit. Z, ZH, V: the same with voice. The lips of U and O are as narrow as the slit itself and would swallow the hiss, so they part while S, SH, Z, ZH, T or D lasts (`lips`: least opening in cm2, chosen so that SH and CH between U and U are about as loud from 2 to 4 kHz as between A and A; before, 20 dB were missing and they sounded like F). In the same way the tongue of I, itself as narrow as the slit, makes room for SH, ZH and CH (`room`); without it the CH of чи and че is silent.
- **R**: the tip of the tongue beats 22 times per second, two or three beats, gaps of about 25 ms and 25 to 30 dB as in the reference. The beat is given, it does not come from the breath.

`speech.rs` turns text into orders with times. Latin letters are read as written (SH, ZH, CH, Y). Russian is read by rule: voiced consonants lose their voice at the end of a word and before voiceless ones, the endings -ого, -его, -тся, silent letters, a glide before Е Ё Ю Я, Ы after Ж Ш Ц. With an accent (а́, or an apostrophe after the vowel: де'вочки) or Ё the stress is known: the stressed vowel is longer and higher, О without stress is A, Е lies half way between I and E. About 200 common words (это, когда, хорошо) are known with their stress; in others without an accent the ending decides (often wrong: an accent helps), and О stays О. A consonant before Е is soft: the tongue passes through I, and this Е is a quarter of the way from Э to I. Words flow into each other up to a comma or stop, and sentences are faster than single words.

**Rhythm and melody.** A stressed vowel lasts about 125 ms, the one before it 75, others 55 to 65 and are dull (А becomes ə because the tongue hardly leaves its rest); the last stress before a stop is the longest. Stress is also louder and firmer, the rest softer with the folds up to 0.28 mm apart. Small words (на, по, и) lean on the next one. The pitch falls slowly over the phrase and climbs 5 to 6 half tones for every stress; the last one falls for a full stop, rises for a comma, rises further and comes back for a question. Lengths and heights are set after eight sentences of the Qwen3-TTS voices, which speak faster still (stressed 80 to 90, others about 50 ms).

Compared with the Qwen3-TTS voices (`tools/voice_refs.py` makes the vowels):

| | Reference | Simulated |
|---|---|---|
| S in read sentences, man: 3.5, 5, 7, 10 kHz | 18, 24, 24, 12 dB | 18, 30, 23, 17 dB |
| SH, the same | 18, 22, 14, 2 dB | 21, 20, 17, 8 dB |
| CH, the same | 20, 22, 18, 5 dB | 21, 19, 16, 9 dB |
| 24 English words, a recogniser (Whisper small.en) chooses the likeliest of the 24 | 23 man, 24 woman | 23 man, 24 woman |
| MA, NA, LA, VA, RA, chosen among the five | 5 and 5 | 5 man, 5 woman |
| the same words, the recogniser writes down what it hears | 16 man, 17 woman | 5 man, 4 woman (before M, N, V and R were corrected) |

In the choice every word's own likelihood is taken out; without that it is 19 and 21 for the simulation. Written down freely most words came out as neighbours ("sheep" for ship, "take it" for ticket, "toffee" for coffee). With a hint which words are possible it is mostly right, without one mostly not.

## Phrases and songs

`phrases/*.json`, **Phrase** on the page, `engine_sim phrase karl` on the command line. `say` is spoken: the Russian alphabet ("Ж=жэ" shows the first and says the second, _ joins two words) and a few sentences. `notes` make it a song:

- "G4/.5 C5 D5/.5~C5/.5 , |": name, octave and beats (1 if left out), `~` slurs notes to one syllable, a comma is a breath, `-/1` a rest, `|` ends a line of text.
- `bpm`; `low`: the lowest note against the voice's own pitch, `sings` in the voice's file moves all songs for it; `pause`: seconds the beat waits for a breath; `scoop`, `fall`: half tones by which notes are reached from below and left downwards; `chorus`: how many lines the verse has.

**Words.** Paste the whole text: a line of text goes to a line of the melody, one syllable to a note, vowels on the beat. With too few syllables short notes are slurred, with too many long ones split, so that a line never moves the next. "Припев" or "Chorus" above a part names it; written once it is sung after every verse. The longest note of a word has its stress, a written О elsewhere is an A. All in one line runs on over the melody, one syllable alone is sung on all notes. The page keeps the words in the browser; for the command line use `--words text.txt`, or put them beside the song (`phrases/anthem_ussr.txt`).

**Breath.** The singer breathes at the commas and in the rests. Before the voice starts and between two words the lungs are compared with what comes until the next breath, at the rate the voice has lately used air. If there is too little the words wait, usually 0.1 to 0.2 s, up to 0.9 s for loud singing; nothing is left out, the song only gets later.

The singer knows how the own folds answer at every pitch (`practised`) and corrects the rest by ear once the pitch has stopped sliding. Held notes get a small vibrato.

The anthem of the Soviet Union (music: Alexander Alexandrov, 1939) follows the score in the Hungarian Wikipedia's article on it. Its words are not in the file.

`"private": true` keeps a phrase out of the published site. Songs under copyright belong there and not into git.

| 98 notes | Man | Woman |
|---|---|---|
| Range | 95 to 253 Hz | 145 to 386 Hz |
| Error of pitch, middle one / 90 % within | 5 / 15 cents | 5 / 19 cents |

Above about 400 Hz the woman's folds jump, hence her lower key.

## Checks (`tests/voice.rs`)

| Check | Result |
|---|---|
| Even tube, first three resonances | within 1.2 % of theory with end correction |
| Damping by the boundary layer, 500 and 2000 Hz | within 22 % of Kirchhoff |
| Shut throat on its soft walls | within 8 % of theory; people: 210 Hz |
| First three resonances of all ten vowels | within 3 % of `wanted` |
| Air out of mouth and nose against air out of the lungs | within 5 % (the walls store some) |
| Pitch, 90 to 210 Hz and 165 to 380 Hz | within 6 % |
| Man: mean flow, greatest flow, loudness at 1 m | about 170 ml/s, 375 ml/s, 65 dB on A |
| Woman | about 85 ml/s, 160 ml/s, 59 dB on A |
| M: mouth silent, nose sounds; P: both silent, then voice again | 40 dB below the vowel and more |
| S sharper than SH, both sharper than L | yes, both voices |
| Hum of M and N low, L not; voice before the mouth opens in VA, LA, MA, NA, ZA; R beats at least twice | yes, both voices |
| Forty seconds without a comma, loud, both voices | breaths between words, each under 1.3 s, all 40 words sung |
| SH, CH beside U, O and I against A, 2 to 4 kHz | at most 9 dB weaker |
| The anthem twice: highest, lowest, last note, air for all of it | within 3, 5 and 2 %, never empty |
| All 18 consonants after and before all five vowels, both voices, both grids | no break, voice to the end |
| 60 wild orders in a row, both voices, both grids | no break |

## Page

`web/voice.html`, `voice.js` (orders, sound), `body.js` (WebGL 2, same helpers as the engine). The page asks for the next piece of sound about 0.1 s ahead and shows what is being heard. At full speed the folds are shown as under a stroboscope: one swing, stretched. Consonants can be held (button or key) and open into the vowel when let go; the box **Words** says what is written, through the same orders as the command line. Slow motion (1/20 to 1/2000) shows every moment, silently.

Calculated in the picture: pressures (colour), widths of throat and mouth and so the tongue, edges of the folds, breath, waves outside. Drawn: skin, bones, cartilage, how the airways lie, the jaw's angle, the side to side width of the mouth. The waves pass the body as if it were not there.

## Limits

- One dimension: no cross modes, so above about 5 kHz only the general level is meaningful.
- Chosen, not derived: damping of the tissue and how it grows, impact stiffness, strength of the hiss, the share heard through the skin (0.3), `effort` (more breath for narrow vowels), size of the unrest.
- The folds move sideways only; no ventricle or false folds in the flow.
- The tongue moves in a straight line from shape to shape. L has no way round its sides, R beats by order, not by itself. The woman's M is close to her N. Between U and U the voiced hisses Z and ZH are weak.
- Chosen for the consonants: strength and band of each hiss (`low`, `edge`; S and SH fitted to the reference in sentences), how long each lasts, how much the throat gives way.
- A high I or U, whose first resonance lies at the pitch, can make the voice jump, as it does with untrained singers.

## Own voice

Copy a file of `voices/`, change it, start the program beside the folder: it appears in the list. New resonances: write them into `wanted`, then `cargo run --release --example tune_voice voices/mine.json`.

## Sources

Story, A parametric model of the vocal tract area function (JASA 2005); Story, Titze, Voice simulation with a body-cover model (JASA 1995); Titze, Story, Rules for controlling low-dimensional vocal fold models (JASA 2002); Alzamendi et al., Triangular body-cover model of the vocal folds (JASA 2022, arXiv 2108.01115); Hanna, Smith, Wolfe, Frequencies, bandwidths and magnitudes of vocal tract resonances (JASA 2016) and How the acoustic resonances of the subglottal tract affect the impedance spectrum (JASA 2018); Weibel, Morphometry of the Human Lung (1963); Flanagan, Speech Analysis, Synthesis and Perception. Read for this: Story 2005, Alzamendi, both papers by Hanna; the others are used as these and textbooks cite them.
