# Lyrics, letter by letter

You have a song and its words. This puts the words on the video while they are sung. Japanese lights up letter by letter, each at its
own moment; English and other languages with spaces word by word.

```bash
ffmpeg-skill setup lyrics        # once: the models, 445 MB
ffmpeg-skill caption song.mp4 --lyrics words.txt --karaoke -o lyrics.mp4
```

It runs on your machine, without Python. Nothing of the song is sent anywhere.

## The words

A plain text file, one line for each line that is sung, in that order. Write a chorus out each time it comes.

```text
[Verse 1]
The morning comes in slowly
over every sleeping street

[Chorus]
大丈夫《だいじょうぶ》 夜は明ける
```

- A line in square brackets is a heading. It is not shown.
- A word in kanji that is sung in another way than it is usually read can have its reading after it, in 《 》. The reading is not shown. It goes to all the kanji that stand together before it: where two words meet, give each its own, `今日《きょう》大丈夫《だいじょうぶ》`.

Each line comes half a second before it is sung, where there is room.

## How it looks

| You write | You get |
|---|---|
| `--karaoke` | the letters fill with colour as they are sung |
| `--karaoke --karaoke-style word` | the letter or word that is sung is larger and in colour |
| `--karaoke --animate beat` | they fill, and all of them swell a little with each beat of the music |
| neither | each line is there while it is sung |

`--font`, `--size`, `--position`, `--highlight-color` and the rest of `ffmpeg-skill caption --help` work as for any captions.
For an editor of your own, `--captions-only transparent` makes a clip with nothing but the words, and
`-o words.srt` writes them as a subtitle file. `--write-words letters.json` has the start and the end of every letter or word.

A song without a picture gets one first, here for 3 minutes: `ffmpeg-skill edit cover.jpg@0-3:00 --audio song.mp3 -o song.mp4`.

## Look at the lines it names

Two things are heard: the voice taken out of the music, and the whole song. Where they do not agree when a line is sung, that line
is named as doubtful (`lyrics.doubtful` with `--json`). Look at those lines before you publish.

If most lines are doubtful the words are of another song, or a part is missing. Then nothing is written, and it says so.

## How exact it is

Measured against times that people marked by hand, January 2027:

| | within 0.1 s | within 0.3 s |
|---|---|---|
| 30 Japanese children's songs, one singer, a band as loud as the voice added by us (3,325 letters) | 95% | 98% |
| 4 published English songs (words) | 79–89% | 93–99% |
| 2 harder ones (words) | 70–72% | 77–79% |

Of the 262 lines of the six English songs 23% were named as doubtful. Among them were 90% of the lines that were wrong. Of the lines
that were not named 98.5% were right.

The English songs are from [JamendoLyrics](https://huggingface.co/datasets/jamendolyrics/jamendolyrics), the Japanese ones from the
song database of the HTS demo by the Nagoya Institute of Technology. They are not part of this repository.

What is hard: two voices that sing different words at the same time, a voice that is changed beyond speech, a long word drawn over
many notes. Songs in other languages than English and Japanese were not measured.

## What does the work

- [Spleeter](https://github.com/deezer/spleeter) (2 stems, Deezer, MIT) takes the voice out of the music.
- [Omnilingual ASR](https://github.com/facebookresearch/omnilingual-asr) (CTC, 300M, Meta, Apache 2.0) says how likely each sound is at each moment.
- The program lays the words over that: of all ways to place them in order, the likeliest.
