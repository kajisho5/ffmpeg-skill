# Data the program carries inside itself

| File | What it does | From | Licence |
|---|---|---|---|
| `faces/yunet-2023mar.onnx` | finds faces in a picture | [YuNet](https://huggingface.co/opencv/face_detection_yunet) (OpenCV Zoo), 2023mar; the input's height and width were made free, nothing else changed | MIT |
| `voice/silero-vad-6.3-16k.onnx` | tells speech from everything else | [Silero VAD](https://github.com/snakers4/silero-vad) 6.3, the 16 kHz model for a whole sequence | MIT |
| `hesitation/ear.bin` | tells an "um" from a word by its sound (English) | taught for this program with the [AMI Meeting Corpus](https://groups.inf.ed.ac.uk/ami/corpus/); 16,897 numbers, little-endian `f32` | the corpus is CC-BY-4.0 |
| `breaks/*.json` | where a line of Japanese, Chinese or Thai may break | [BudouX](https://github.com/google/budoux) 0.11.0 models | Apache-2.0 |
| `fonts/Inter-ExtraBold.ttf` | captions in Latin, Cyrillic and Greek letters | [Inter](https://rsms.me/inter/) through @expo-google-fonts/inter 0.4.3 | OFL-1.1 |

Each folder holds its licence text. The speech model is not here: it is 77 to 250 MB and is fetched
once, when asked for (`ffmpeg-skill setup speech`).
