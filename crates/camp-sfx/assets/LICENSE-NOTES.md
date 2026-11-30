# Licence notes for the sound effects

The 21 clips in `sfx/` were generated with ElevenLabs Sound Effects
(`eleven_text_to_sound_v3`) on 2026-11-30, on the project owner's paid
Starter plan, then trimmed and normalised by `../tools/process.py`.

**They are not covered by the repository's MIT licence.** What may be done with
them is set by ElevenLabs' terms, summarised below as read on 2026-11-30. This
is a reading of the terms, not legal advice.

## What the terms say

ElevenLabs Terms of Service, last updated 9 October 2026
(<https://elevenlabs.io/terms-of-use>):

- §4(c)(ii): "as between you and ElevenLabs, you retain all rights in and to
  your Output."
- §1(c): free users "may only use the Services for non-commercial purposes";
  paid users "may use the Services for commercial purposes". These clips were
  made on a paid plan.

ElevenCreative Terms, Exhibit 4 (Sound Effects), last updated 9 October 2026
(<https://elevenlabs.io/sound-effects-terms>, same text at
<https://elevenlabs.io/creative-terms>):

- Allowed: "You may use, reproduce, modify, distribute, publicly perform, and
  display Output … including by incorporating it into films, trailers,
  advertising, video, games, applications, and other productions", for
  commercial purposes only where the plan permits it.
- Condition: "You may exercise those rights only in respect of Output combined
  with other material."
- Not allowed: "you may not sell, resell, license, sublicense, distribute, or
  otherwise commercially exploit Output, or any part of it, on a standalone
  basis", nor "make Output available as isolated audio files or samples" or "as
  part of any sound, sample, effects, or music library or other collection of
  sounds".
- No attribution is required.

## What that means here

| Use | Status |
| --- | --- |
| Playing the clips inside the Summer Camp app | Allowed. An application is a named use. |
| Shipping them compiled into the app binary (`include_bytes!`) | Allowed. They are distributed as part of the application. |
| Publishing them as loose `.ogg` files in a public source repository | **Unclear.** The repository is the application's source, so they are arguably "combined with other material". But anyone can download the folder as a set of isolated audio files, which is close to what the "isolated audio files" and "collection of sounds" restrictions describe. |
| Licensing them under MIT, CC or any other open licence | **Not allowed.** That would sublicense Output on a standalone basis. |
| Someone else reusing them outside Summer Camp | Not granted by this repository. Forks that keep them inside Summer Camp are in the same position as the original. |

## Options for the public repository

1. **Ask ElevenLabs** (or check for an updated FAQ) whether keeping the clips
   in an open-source app's repository counts as "combined with other material".
   This is the only way to remove the doubt.
2. **Keep the clips out of the public tree.** Store them in a private location
   and fetch them at build or packaging time, with `camp-sfx` falling back to
   silence when they are missing. Public builds from source would then have no
   sounds.
3. **Replace them** with CC0 or self-made sounds if the project wants the whole
   repository to be freely reusable.

Until one of these is decided, treat the files as "all rights reserved, for use
in Summer Camp only".
