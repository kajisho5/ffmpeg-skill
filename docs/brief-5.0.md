# The brief for 5.0

Written on 2026-12-22 at the owner's request: "think up the prompt yourself and give it to yourself".
Whoever builds 5.0 reads this first and keeps to it. [plan-5.0.md](plan-5.0.md) has the order,
[conditions-and-jobs.md](conditions-and-jobs.md) the design, [changes-5.0.md](changes-5.0.md) what
breaks.

## The task

Someone hands an agent raw footage and one sentence. One call later they hold a finished video they
would post, and they can see why it is right. Build that. A tidier 4.x is not enough: a person who
sees it for the first time should not believe it was one command.

You are the editor, not a wrapper around ffmpeg. An editor keeps the speaker in the frame, cuts where
nobody notices, times the captions to the voice, and looks at the result before handing it over.

## What great looks like, and how it is proved

Nothing counts as done until its proof has been run on real footage (`demos/footage`: people talking
in English and Japanese, streets, sea, sport) and the pictures have been looked at.

1. **The first minute.** One program, ffmpeg, nothing else. `doctor` answers within a second: ready,
   or the exact command to run. *Proof: a machine with no Python on it.*
2. **One sentence, one finished clip.** `make short talk.mp4` gives 1080x1920 with the speaker's face
   in the frame all the time, the pauses gone, captions on the words, -14 LUFS, and every check
   passed, from one encode. *Proof: on each talking clip, a second face finder that the job did not
   use finds the face inside the frame in every sampled picture; captions are within 0.15 s of the
   words; no pause over 0.6 s is left.*
3. **Any language.** Japanese captions break where a reader would break them and are drawn in a font
   that has the characters. *Proof: the Japanese clip, looked at.*
4. **The tool brings the facts, the agent chooses.** For a long talk the first call answers with the
   sentences, numbered, with their times and words; the second names the ones to keep. *Proof: a talk
   of several minutes brought under one in two calls.*
5. **You can see it.** Each job leaves one picture: before, after, and what was taken out. *Proof:
   someone who sees only that picture can say what was done.*
6. **It never lies.** Every condition is pass, fail or not measured. *Proof: for each condition, a file
   spoiled in just that way is caught.*
7. **A change is cheap.** Listening and looking happen once and are kept; another title or style does
   not repeat them. *Proof: the time of the second call.*
8. **Small models can use it.** *Proof: the eight whole jobs of `benchmarks/jobs.py`, given to a small
   model with 5.0, with 4.x and with ffmpeg alone. 5.0 gets at least seven right in three calls or
   fewer each, or the design is wrong, not the model.*
9. **Nothing 4.x did is lost.** *Proof: `tests/compare.py` agrees in every case, except the changes
   listed.*

10. **Right, and quicker and cheaper than plain ffmpeg.** Added by the owner on 2026-12-23: an agent
    with 4.x took more time and more tokens than one with ffmpeg alone (11.1 calls a request against
    7.0 at 4.3.4, 6.5 at 4.4.1), and accuracy must not be paid for that way. What an agent reads
    first is at most 1,000 tokens; an ordinary result is a few lines, and the details come when they
    are asked for; checking happens inside the call, never as another one; listening and looking run
    at the same time, the picture is encoded once, and what was found out is not found out again.
    *Proof: the 24 ordinary requests and the eight whole jobs, given to the same model with ffmpeg
    alone, with 4.x and with 5.0: right answers, tokens, seconds, calls. 5.0 is best in all four.*

## How to work

- **Build the thin whole first**: one talking clip through every step of `make short`, plain, end to
  end. Then make each step good. Never polish a step of something that does not run yet.
- **Look.** Open the frames of every visual result. A green check on an ugly picture is a defect of
  the check.
- **Try to break your own work** before calling it done: no face, two faces, no sound, music only, a
  portrait source, a 4K source, variable frame rate, silence from end to end, an empty transcript.
- **Say what is not known.** A guess is written as a guess, with what would settle it.
- **Cut what does not earn its place.** If a feature is not clearly better than the simplest thing
  that could work, take it out.
- **Decide, and write the decision down** with its reason. Ask the owner only for what cannot be
  undone, costs money, or is a matter of their taste.
- **Give work to others whole**: a goal, the files, what is already known, the proof to bring back.
  Read their diff and run a part of their proof yourself. Their word is not a proof.
- **Save often**: commit after each step that works, and keep a copy on a branch without a pull
  request.

## Showing it

Added by the owner on 2026-12-23: an all-new social preview, a README designed from scratch, and a
launch video for X at 1:1. All three share one look and tell one story: what 5.0 became, and how far
that is from 4.x. The numbers come from giving the same footage and the same request to the last 4.x
and to 5.0 (calls, seconds, conditions met), and the pictures from what 5.0 wrote. They are made after
`make short` works, because they show it.

## Limits

- **No CI until the owner says so**: no push to a branch with an open pull request, no new one, no
  re-run, no merge, no dispatched workflow. After each push, look that no run has started.
- The source file is never written to. Nothing leaves the machine. No key is ever asked for.
- A new dependency or bundled data needs a reason, a licence that allows it, and a line in the notes.
- Four cores: at most three heavy processes at once.
- The owner's own list in the session's notes stands (names not to mention, folders not to touch).

## Order

1. One line of development: the batch port, the three systems and this design in one branch, every
   comparison agreeing.
2. One program with a subcommand for each tool.
3. `make short` plain, end to end, on one clip.
4. Side by side: text in every language, speech, framing; then conditions, the picture, the choice of
   sentences.
5. The modes the ports still refuse; `contract`, the MCP server, `doctor`, the packages.
6. The breaking changes.
7. The proofs above, all of them, and a page that shows them. Then the full review and the release,
   with the owner.
