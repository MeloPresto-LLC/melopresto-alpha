# MeloSinger voice attribution

Voice: Katy. Recordings by digifishmusic, published on Freesound on 2007-12-16 in the [Katy pack](https://freesound.org/people/digifishmusic/packs/2576/). The individual source pages identify these recordings as [Creative Commons Attribution 4.0](https://creativecommons.org/licenses/by/4.0/), verified 2026-11-14. No endorsement by the performer or uploader is implied.

| Recorded sound | Original source page | Downloaded file |
| --- | --- | --- |
| Solfege – Do | [Freesound source](https://freesound.org/people/digifishmusic/sounds/44929/) | assets/sources/note060-do.wav |
| Solfege – Re | [Freesound source](https://freesound.org/people/digifishmusic/sounds/44934/) | assets/sources/note062-re.wav |
| Solfege – Me, used as the ordinary Mi syllable | [Freesound source](https://freesound.org/people/digifishmusic/sounds/44933/) | assets/sources/note064-mi.wav |
| Solfege – Fa | [Freesound source](https://freesound.org/people/digifishmusic/sounds/44931/) | assets/sources/note065-fa.wav |
| Solfege – So | [Freesound source](https://freesound.org/people/digifishmusic/sounds/44935/) | assets/sources/note067-so.wav |
| Solfege – La | [Freesound source](https://freesound.org/people/digifishmusic/sounds/44932/) | assets/sources/note069-la.wav |
| Solfege – Ti | [Freesound source](https://freesound.org/people/digifishmusic/sounds/44936/) | assets/sources/note071-ti.wav |
| Solfege – Do_2 | [Freesound source](https://freesound.org/people/digifishmusic/sounds/44930/) | assets/sources/note072-do.wav |

The original recordings were obtained from Chengu Wang's [solfege-samples repository](https://github.com/wcgbg/solfege-samples), commit 5929af86329852f8e1d06e6f0643470a06c08c63, under samples/katy/notes-orig/. Byte digests for the shipped source and prepared assets are in assets/sha256.json. The repository's program code is under the GNU General Public License version 3; no program code from that repository was copied or used for this assembly. The original audio is used under the individual recordings' attribution license.

Changes for MeloSinger: stereo downmix, sample-rate conversion, segmentation, pitch-synchronous resynthesis with Praat, vowel assembly, phase-aligned sustain loops, crossfades, and level adjustments. The sustained vowels retain human source cycles; pitch and duration are controlled by the instrument. The experimental oo vowel is derived from a human o recording. No trained voice model is included. The source label “Me” supplies ordinary Mi. Prepared audio remains under Creative Commons Attribution 4.0. Preparation tooling uses Praat through Parselmouth outside the plug-in; neither is linked into the distributed instrument.
