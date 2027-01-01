# Find a command from an earlier skill

ffmpeg-skill 5.6 brought together 19 skills its author had published in repositories of their own.
This lookup covers 195 declarations from their 19 pinned contracts. A matching name alone
does not establish equivalent options, timing or output. Read the operation help
before translating requests. Retain the original inputs until verification passes.

- **Project** means the operation is recognized by the project importer.
- **Name** means a matching entry point exists.
- **Related** gives a starting point for some of the work.
- **Diagnostic** directs administrative requests to shared tooling.
- **Open** means a dedicated mapping has not been established.

## Examples and verification

Run `ffmpeg-skill contract --json` to see available operations and input shapes.
Use `ffmpeg-skill contract --diagnose --json` for shared capability checks.
For a media operation, check the new parameters and inspect the result independently.

```sh
ffmpeg-skill video-editing/cut --help
ffmpeg-skill edit input.mp4 --from 2 --to 5 -o clip.mp4 --json
ffmpeg-skill probe clip.mp4 --json
```

[Native JSON examples](../extensions/examples.json) are keyed by command.
[Integration setup](../extensions/README.md) describes optional engines.
[Verification by feature](feature-map.md) links to the underlying code.
To check a JSON example, run it on the CLI and through MCP, then compare the results.
For example, for two disjoint rectangles the following should report zero matches.

```sh
ffmpeg-skill detection/score '{"truth":[[0,0,20,20]],"found":[[80,0,20,20]],"threshold":0}' --json
```

## [video-editing-skill](https://github.com/kajisho5/video-editing-skill/blob/4512dbf5c904402354ef396b39233f12cdb8678a/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `CONCAT` | Project | `video-editing/run` | Project schema and output checks |
| `CONDENSE` | Project | `video-editing/run` | Project schema and output checks |
| `CROP` | Project | `video-editing/run` | Project schema and output checks |
| `CUT` | Project | `video-editing/run` | Project schema and output checks |
| `FILL` | Project | `video-editing/run` | Project schema and output checks |
| `FIT` | Project | `video-editing/run` | Project schema and output checks |
| `FREEZE` | Project | `video-editing/run` | Project schema and output checks |
| `IMAGE_INSERT` | Project | `video-editing/run` | Project schema and output checks |
| `OVERLAY` | Project | `video-editing/run` | Project schema and output checks |
| `PUNCH_IN` | Project | `video-editing/run` | Project schema and output checks |
| `RESIZE` | Project | `video-editing/run` | Project schema and output checks |
| `REVERSE` | Project | `video-editing/run` | Project schema and output checks |
| `ROTATE` | Project | `video-editing/run` | Project schema and output checks |
| `SPEED` | Project | `video-editing/run` | Project schema and output checks |
| `TRIM` | Project | `video-editing/run` | Project schema and output checks |
| `video-editing/concat` | Name | `video-editing/concat` | FFmpeg · join |
| `video-editing/condense` | Name | `video-editing/condense` | FFmpeg · cut |
| `video-editing/crop` | Name | `video-editing/crop` | FFmpeg · crop |
| `video-editing/cut` | Name | `video-editing/cut` | FFmpeg · cut |
| `video-editing/fill` | Name | `video-editing/fill` | FFmpeg · fit |
| `video-editing/fit` | Name | `video-editing/fit` | FFmpeg · fit |
| `video-editing/freeze` | Name | `video-editing/freeze` | FFmpeg · freeze |
| `video-editing/image_insert` | Name | `video-editing/image_insert` | FFmpeg · insert |
| `video-editing/overlay` | Name | `video-editing/overlay` | FFmpeg · overlay |
| `video-editing/punch_in` | Related | `video-editing/run` | Project schema and output checks |
| `video-editing/resize` | Name | `video-editing/resize` | FFmpeg · fit |
| `video-editing/reverse` | Name | `video-editing/reverse` | FFmpeg · reverse |
| `video-editing/rotate` | Name | `video-editing/rotate` | FFmpeg · fit |
| `video-editing/speed` | Name | `video-editing/speed` | FFmpeg · fit |
| `video-editing/trim` | Name | `video-editing/trim` | FFmpeg · cut |

## [audio-production-skill](https://github.com/kajisho5/audio-production-skill/blob/85e3d976385537f164996a571ad7664ec289c917/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `GAIN` | Project | `audio-production/run` | Project schema and output checks |
| `TRIM` | Project | `audio-production/run` | Project schema and output checks |
| `CUT` | Project | `audio-production/run` | Project schema and output checks |
| `SILENCE_REMOVE` | Project | `audio-production/run` | Project schema and output checks |
| `FADE_IN` | Project | `audio-production/run` | Project schema and output checks |
| `FADE_OUT` | Project | `audio-production/run` | Project schema and output checks |
| `NORMALIZE` | Project | `audio-production/run` | Project schema and output checks |
| `MIX` | Project | `audio-production/run` | Project schema and output checks |
| `MIX_TRACKS` | Project | `audio-production/run` | Project schema and output checks |
| `MIX_AT` | Project | `audio-production/run` | Project schema and output checks |
| `AUTOMIX` | Project | `audio-production/run` | Project schema and output checks |
| `MONO` | Project | `audio-production/run` | Project schema and output checks |
| `STEREO` | Project | `audio-production/run` | Project schema and output checks |
| `DOWNMIX` | Project | `audio-production/run` | Project schema and output checks |
| `NOISE_REDUCTION` | Project | `audio-production/run` | Project schema and output checks |
| `DYNAMICS` | Project | `audio-production/run` | Project schema and output checks |
| `VOICE_CLEANUP` | Project | `audio-production/run` | Project schema and output checks |
| `FILLER_REMOVE` | Project | `audio-production/run` | Project schema and output checks |
| `LOUDNESS_SET` | Project | `audio-production/run` | Project schema and output checks |
| `STEMS` | Project | `audio-production/run` | Project schema and output checks |
| `CONCAT` | Project | `audio-production/run` | Project schema and output checks |
| `MATCH_REFERENCE` | Project | `audio-production/run` | Project schema and output checks |
| `audio-production/run` | Name | `audio-production/run` | Project schema and output checks |

## [color-grading-skill](https://github.com/kajisho5/color-grading-skill/blob/07e40a42ea7ae62d25174fd83cbd732a4f40ff5a/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `HDR_TO_SDR` | Project | `color-grading/run` | Project schema and output checks |
| `LUT_APPLY` | Project | `color-grading/run` | Project schema and output checks |
| `RETAG` | Project | `color-grading/run` | Project schema and output checks |
| `STRIP_DOVI` | Project | `color-grading/run` | Project schema and output checks |
| `PRIMARY_CORRECTION` | Project | `color-grading/run` | Project schema and output checks |
| `OCIO_TRANSFORM` | Project | `color-grading/run` | Project schema and output checks |
| `LEGALIZE` | Project | `color-grading/run` | Project schema and output checks |
| `MATCH_CAMERA` | Project | `color-grading/run` | Project schema and output checks |
| `color-grading/run` | Name | `color-grading/run` | Project schema and output checks |

## [motion-graphics-skill](https://github.com/kajisho5/motion-graphics-skill/blob/66a496c6a1ad2923d268732966ce37f754e54bda/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `motion-graphics/run` | Name | `motion-graphics/run` | Project schema and output checks |
| `title` | Project | `motion-graphics/run` | Project schema and output checks |
| `lower_third` | Project | `motion-graphics/run` | Project schema and output checks |
| `text_overlay` | Project | `motion-graphics/run` | Project schema and output checks |
| `image_overlay` | Project | `motion-graphics/run` | Project schema and output checks |
| `video_overlay` | Project | `motion-graphics/run` | Project schema and output checks |
| `bug` | Project | `motion-graphics/run` | Project schema and output checks |
| `chapter` | Project | `motion-graphics/run` | Project schema and output checks |
| `progress` | Project | `motion-graphics/run` | Project schema and output checks |
| `countdown` | Project | `motion-graphics/run` | Project schema and output checks |
| `sticker` | Project | `motion-graphics/run` | Project schema and output checks |
| `hook` | Project | `motion-graphics/run` | Project schema and output checks |
| `meme` | Project | `motion-graphics/run` | Project schema and output checks |
| `shape` | Project | `motion-graphics/run` | Project schema and output checks |
| `logo` | Project | `motion-graphics/run` | Project schema and output checks |
| `rendered_layer` | Project | `motion-graphics/run` | Project schema and output checks |

## [subtitle-skill](https://github.com/kajisho5/subtitle-skill/blob/77355f55b23f371832b5d7b2d45b41a0d7ad61e4/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `generate` | Name | `subtitle/generate` | Native JSON example |
| `mux` | Name | `subtitle/mux` | FFmpeg · caption |
| `render` | Name | `subtitle/render` | FFmpeg · caption |
| `translate` | Open | — | Keep the original workflow. |

## [thumbnail-skill](https://github.com/kajisho5/thumbnail-skill/blob/f0d26d4cb037cb84a3c27f78607f62d7a06c0b75/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `thumbnail/validate` | Open | — | Keep the original workflow. |
| `thumbnail/render` | Open | — | Keep the original workflow. |
| `thumbnail/extract_frame` | Name | `thumbnail/extract_frame` | FFmpeg · look |
| `thumbnail/render_batch` | Open | — | Keep the original workflow. |
| `thumbnail/render_layers` | Open | — | Keep the original workflow. |
| `thumbnail/render_variants` | Open | — | Keep the original workflow. |
| `thumbnail/choose_frame` | Related | `thumbnail/contact_sheet` | FFmpeg · look |
| `thumbnail/place_text` | Related | `motion-graphics/place` | Native JSON example |
| `thumbnail/generate_background` | Open | — | Keep the original workflow. |

## [nle-bridge-skill](https://github.com/kajisho5/nle-bridge-skill/blob/0bffc614bc2f5b272a9921f517b827872e498b78/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `nle-bridge/export` | Name | `nle-bridge/export` | Native JSON example |
| `nle-bridge/conform` | Name | `nle-bridge/conform` | Native JSON example |
| `nle-bridge/diff` | Name | `nle-bridge/diff` | Native JSON example |
| `nle-bridge/import` | Name | `nle-bridge/import` | Native JSON example |

## [slide-sync-skill](https://github.com/kajisho5/slide-sync-skill/blob/e3045c5c158f2fbb38db61b48ef28f0cdd574620/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `slide-sync/detect` | Name | `slide-sync/detect` | FFmpeg · scenes |
| `slide-sync/chapters` | Name | `slide-sync/chapters` | Native JSON example |
| `slide-sync/import` | Related | `slide-sync/chapters` | Native JSON example |
| `slide-sync/match` | Related | `slide-sync/decide` | Native JSON example |
| `slide-sync/insert` | Name | `slide-sync/insert` | FFmpeg · broll |
| `slide-sync/layout` | Open | — | Keep the original workflow. |
| `slide-sync/clean` | Open | — | Keep the original workflow. |

## [media-analysis-skill](https://github.com/kajisho5/media-analysis-skill/blob/cdfaf427fc026835991494a106fdaae58feeae45/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `media-analysis/audio` | Open | — | Keep the original workflow. |
| `media-analysis/events` | Related | `media-analysis/highlights` | Native JSON example |
| `media-analysis/integrity` | Open | — | Keep the original workflow. |
| `media-analysis/loudness` | Name | `media-analysis/loudness` | FFmpeg · loudness |
| `media-analysis/noise` | Open | — | Keep the original workflow. |
| `media-analysis/picture` | Open | — | Keep the original workflow. |
| `media-analysis/probe` | Name | `media-analysis/probe` | FFmpeg · probe |
| `media-analysis/scenes` | Name | `media-analysis/scenes` | FFmpeg · scenes |
| `media-analysis/signals` | Open | — | Keep the original workflow. |
| `media-analysis/silence` | Name | `media-analysis/silence` | FFmpeg · silence |
| `media-analysis/streams` | Open | — | Keep the original workflow. |
| `media-analysis/style` | Open | — | Keep the original workflow. |
| `media-analysis/timing` | Open | — | Keep the original workflow. |
| `media-analysis/vad` | Open | — | Keep the original workflow. |
| `media-analysis/video` | Open | — | Keep the original workflow. |

## [qc-skill](https://github.com/kajisho5/qc-skill/blob/df73a07105fba979192273cfb863dc72cbd634b6/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `inspect` | Name | `qc/inspect` | FFmpeg · check |
| `check` | Related | `qc/streams`, `qc/word_sync`, `qc/cuts` | Native JSON example |
| `validate` | Open | — | Keep the original workflow. |
| `qc/check` | Related | `qc/streams`, `qc/word_sync`, `qc/cuts` | Native JSON example |
| `qc/inspect` | Name | `qc/inspect` | FFmpeg · check |
| `qc/run` | Related | `qc/inspect`, `qc/streams` | FFmpeg · check, Native JSON example |

## [transcription-skill](https://github.com/kajisho5/transcription-skill/blob/5485c60100ec525d804f79e2533bdb1748d68ecc/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `transcription/transcribe` | Related | `transcription/infer` | Configured worker |
| `transcription/segments` | Open | — | Keep the original workflow. |
| `transcription/export` | Open | — | Keep the original workflow. |
| `transcription/speakers` | Related | `diarization/assign` | Native JSON example |
| `transcription/find` | Name | `transcription/find` | Native JSON example |
| `transcription/select` | Name | `transcription/select` | Native JSON example |
| `transcription/check` | Open | — | Keep the original workflow. |
| `transcription/microphones` | Open | — | Keep the original workflow. |
| `transcription/batch` | Open | — | Keep the original workflow. |

## [ingest-skill](https://github.com/kajisho5/ingest-skill/blob/2cf296f99ade63d1ff7e6f88ae3d582073224c74/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `ingest/offload` | Related | `ingest/copy` | FFmpeg · copy |
| `ingest/verify` | Related | `ingest/compare` | Native JSON example |
| `ingest/inventory` | Open | — | Keep the original workflow. |
| `ingest/fetch` | Open | — | Keep the original workflow. |
| `ingest/rename` | Open | — | Keep the original workflow. |

## [voice-enhance-skill](https://github.com/kajisho5/voice-enhance-skill/blob/42a95bb70889edaa43fc6cf78c40c0d40d336dc0/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `voice-enhance/isolate` | Related | `voice-enhance/infer` | Configured worker |
| `voice-enhance/dereverb` | Related | `voice-enhance/infer` | Configured worker |
| `voice-enhance/bleed-reduce` | Related | `voice-enhance/infer` | Configured worker |
| `voice-enhance/remux` | Name | `voice-enhance/remux` | FFmpeg · audio |
| `voice-enhance/doctor` | Diagnostic | `contract --diagnose --json` | Check the requested engine separately. |
| `voice-enhance/engines` | Diagnostic | `contract --diagnose --json` | Check the requested engine separately. |
| `voice-enhance/contract` | Diagnostic | `contract --json` | Check the requested engine separately. |

## [detection-skill](https://github.com/kajisho5/detection-skill/blob/3b5ca8415d43c1f8f675056bb5ec02c4fb8f25c1/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `detection/faces` | Related | `detection/infer` | Configured worker |
| `detection/text` | Related | `detection/ocr` | Tesseract |
| `detection/objects` | Open | — | Keep the original workflow. |
| `detection/tracks` | Open | — | Keep the original workflow. |
| `detection/shots` | Related | `detection/infer` | Configured worker |
| `detection/reframe` | Name | `detection/reframe` | FFmpeg · fit |
| `detection/speakers` | Open | — | Keep the original workflow. |
| `detection/pii` | Open | — | Keep the original workflow. |
| `detection/rank` | Open | — | Keep the original workflow. |
| `detection/check` | Related | `detection/score`, `detection/cer` | Native JSON example |

## [diarization-skill](https://github.com/kajisho5/diarization-skill/blob/231f1fefb10c2b8137bef7b100e8df26dc9a7674/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `diarization/diarize` | Related | `diarization/infer` | Configured worker |
| `diarization/assign` | Name | `diarization/assign` | Native JSON example |
| `diarization/enroll` | Open | — | Keep the original workflow. |
| `diarization/name` | Open | — | Keep the original workflow. |
| `diarization/check` | Open | — | Keep the original workflow. |
| `diarization/score` | Name | `diarization/score` | Native JSON example |

## [dubbing-skill](https://github.com/kajisho5/dubbing-skill/blob/f5ff3a538fc68f0f13af40fa483a6e27647af772/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `dubbing/narrate` | Related | `dubbing/infer` | Configured worker |
| `dubbing/dub` | Related | `dubbing/fit`, `dubbing/timing`, `dubbing/infer`, `dubbing/mix` | Native JSON example, Configured worker, FFmpeg · audio |
| `dubbing/audio-description` | Open | — | Keep the original workflow. |
| `dubbing/fit` | Name | `dubbing/fit` | Native JSON example |
| `dubbing/terms` | Open | — | Keep the original workflow. |
| `dubbing/watermark` | Open | — | Keep the original workflow. |
| `dubbing/doctor` | Diagnostic | `contract --diagnose --json` | Check the requested engine separately. |
| `dubbing/engines` | Diagnostic | `contract --diagnose --json` | Check the requested engine separately. |
| `dubbing/contract` | Diagnostic | `contract --json` | Check the requested engine separately. |

## [sound-design-skill](https://github.com/kajisho5/sound-design-skill/blob/67a5c18f490244279e2da8d26e7a9d1e86d6d3ad/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `sound-design/generate-bgm` | Related | `sound-design/infer` | Configured worker |
| `sound-design/generate-sfx` | Related | `sound-design/infer` | Configured worker |
| `sound-design/library-import` | Open | — | Keep the original workflow. |
| `sound-design/library-index` | Open | — | Keep the original workflow. |
| `sound-design/library-pick` | Open | — | Keep the original workflow. |
| `sound-design/loop-bed` | Name | `sound-design/loop-bed` | FFmpeg · pcm |
| `sound-design/stinger` | Open | — | Keep the original workflow. |
| `sound-design/seam-check` | Name | `sound-design/seam-check` | FFmpeg · pcm |
| `sound-design/sfx-cues` | Related | `sound-design/cues` | Native JSON example |
| `sound-design/doctor` | Diagnostic | `contract --diagnose --json` | Check the requested engine separately. |
| `sound-design/engines` | Diagnostic | `contract --diagnose --json` | Check the requested engine separately. |
| `sound-design/contract` | Diagnostic | `contract --json` | Check the requested engine separately. |

## [remotion-ffmpeg-skill](https://github.com/kajisho5/remotion-ffmpeg-skill/blob/104fdd1f62d122d4decba8759fc7e56c475af1f5/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `analyze` | Related | `remotion-ffmpeg/frames` | Native JSON example |
| `init` | Open | — | Keep the original workflow. |
| `still` | Open | — | Keep the original workflow. |
| `render` | Name | `remotion-ffmpeg/render` | Node, renderer and browser |
| `deliver` | Name | `remotion-ffmpeg/deliver` | FFmpeg · overlay |
| `pipeline` | Open | — | Keep the original workflow. |
| `doctor` | Diagnostic | `contract --diagnose --json` | Check the requested engine separately. |

## [hyperframes-skill](https://github.com/kajisho5/hyperframes-skill/blob/e71726f01211b41c2de51e9d04b2f32cf20e8683/contract/contract.json)

| Earlier declaration | Mapping | Current command | Dependencies or verification |
|---|---|---|---|
| `batch` | Open | — | Keep the original workflow. |
| `doctor` | Diagnostic | `contract --diagnose --json` | Check the requested engine separately. |
| `preview` | Open | — | Keep the original workflow. |
| `probe` | Name | `hyperframes/probe` | FFmpeg · probe |
| `render` | Name | `hyperframes/render` | Node, renderer and browser |
| `scene` | Open | — | Keep the original workflow. |
| `template` | Open | — | Keep the original workflow. |
