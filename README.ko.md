<!-- short -->
<p align="center">
  <a href="https://kajisho5.github.io/ffmpeg-skill/"><img src="brand/hero.webp" width="960" alt="ffmpeg-skill 5. “Say what should change.” AI 에이전트를 위한 영상 편집. 밤의 항구, 젖은 돌바닥 위에 투명한 유리판 120장으로 이루어진 숫자 5가 서 있다. 영상이 프레임을 쌓은 것이듯 유리판이 차례로 늘어서 있고, 초록색 레이저가 모든 판을 통과한다."></a>
</p>

<h1 align="center">AI 에이전트에게 맡기는 영상 편집</h1>

<p align="center">
  무엇을 바꿀지 말하면 명령 하나로 한 번에 인코딩하고, 만든 파일을 검사합니다.<br>
  <sub>기본 편집은 로컬 FFmpeg로 실행 · 계정과 API 키 불필요</sub>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README.ja.md">日本語</a> · <a href="README.zh-CN.md">简体中文</a> · <b>한국어</b> · <a href="README.pt-BR.md">Português</a></p>

`npx`를 쓰려면 Node.js 18 이상이 필요합니다. 독립 실행 파일로 기본 편집을 할 때는 Node.js가 필요 없습니다.
**출처가 불분명한 미디어는 정보를 읽기 전에도 [실행 환경을 격리하세요](SECURITY.md#untrusted-uploads).**
직접 촬영한 영상처럼 신뢰할 수 있는 파일은 격리하지 않아도 됩니다. 대부분의 Linux에서는 그래픽 카드(`--hw`)를 쓸 때를 제외하고 FFmpeg가 해당 작업의 파일만 읽고 쓸 수 있고 네트워크에 연결할 수 없도록 [자동으로 제한합니다](SECURITY.md#ffmpeg-shut-in). 다만 실행 환경 격리를 대신하지는 않습니다. 외부 엔진, 렌더링 프로젝트 또는 클라우드 에이전트를 사용하기 전에 [개인정보 처리 안내](PRIVACY.md)를 읽어 보세요.

```bash
npx ffmpeg-skill setup
```

[카메라 한 대로 촬영한 인터뷰](docs/interview.md)에서는 두 사람의 위치와 발화 구간 또는 저장한 화자 분리 결과를 이용해 전환을 미리 볼 수 있습니다. 여러 원본을 이어 붙인 시간 기준의 자막에는 `--caption-clock source`를 사용하세요. [기존 명령어 대응표](docs/legacy-commands.md)도 확인하세요.

`make short --page --json`으로 만든 HTML을 공유하기 전에 `page_media.embedded`를 확인하세요. 미리보기에는 삭제한 장면을 포함한 원본 전체가 들어갑니다. 원본이 300초를 넘거나 미리보기 생성에 실패하면 재생에 원본 파일이 필요합니다. 완성된 동영상은 별도 파일입니다.

대사 아래 **Source** 시간을 누르면 원본의 해당 위치로 이동합니다. **Copy cut times**로 원본과 편집본의 구간별 시작 및 종료 시간을 복사합니다. **Individual pauses**에서 원하는 쉼만 복원할 수 있습니다.

사용 중인 에이전트(Claude Code, Cursor, Codex, Gemini CLI, GitHub Copilot, OpenCode, Muse Code)가 찾는 위치에 스킬을 넣고, FFmpeg가 없으면 함께 설치합니다. 그다음에는 에이전트에게 이렇게 말하면 됩니다.

> talk.mp4로 쇼츠를 만들어 줘. 제목은 "무엇을 바꿀지 말하세요"로.

에이전트는 명령을 한 번만 실행합니다.

```bash
ffmpeg-skill make short talk.mp4 --title "무엇을 바꿀지 말하세요"
```

<p><img src="brand/short.png" alt="영상과 함께 저장되는 그림. 이전: 1280×720 가로 화면, 13.0초, 남긴 부분이 표시되어 있다. 이후: 1080×1920 세로 영상의 두 순간, 5.6초, 말하고 있는 단어가 노란색으로 보인다."></p>

## 세 가지 명령

- **`edit`**: 바꾸고 싶은 점을 원하는 만큼 한꺼번에 말합니다.
  `ffmpeg-skill edit talk.mp4 -o out.mp4 --from 0:15 --to 0:25 --frame 9:16 --captions auto --lufs -14`
- **`make short`**: 말하는 영상을 세로 쇼츠로 만듭니다. 말이 없는 구간을 빼고, 얼굴을 화면 안에 유지하고, 단어 단위로 자막을 표시합니다.
- **`review`**: 브라우저에서 직접 편집합니다. 단어에 줄을 그으면 영상도 그 부분이 잘립니다.

말을 자막으로 만들거나 "음", "어" 같은 군말을 빼려면 무엇으로 들을지 처음에 한 번만 고르세요.

- **Whisper small**: 프로그램이 직접 실행하며 Python이 필요 없습니다. `npx ffmpeg-skill setup speech` (250 MB)
- **원하는 음성 인식 프로그램**: whisper.cpp, faster-whisper, Parakeet 등. [설정 하나](docs/listeners.md)로 연결합니다.

나머지 기능은 이것 없이도 모두 쓸 수 있습니다.

**노래 가사를 한 글자씩:** `ffmpeg-skill caption song.mp4 --lyrics words.txt --karaoke`를 실행하면 노래하는 목소리에 맞춰 가사가 한 글자씩 켜집니다. 처음 한 번만 `ffmpeg-skill setup lyrics`(445 MB)가 필요하고, 모두 내 컴퓨터에서 처리합니다. [설명(영어)](docs/lyrics.md)

**새 버전으로:** `ffmpeg-skill update`. 에이전트에게 부탁해도 됩니다. 프로그램과 설명서가 함께 바뀌고, 도중에 실패하면 모두 그대로입니다. `update --rollback`으로 이전 버전으로 돌아갑니다. `update --auto on`을 하면 ffmpeg-skill을 사용할 때 하루에 한 번쯤 스스로 업데이트합니다. 직접 켜기 전에는 꺼져 있고, CI나 `FFMPEG_SKILL_ROOTS`로 폴더를 제한한 경우에도 동작하지 않습니다.

## 에이전트가 FFmpeg 명령을 직접 쓰게 하면 안 되나요?

같은 일상적인 요청 24가지를 방식마다 세 번씩 시키고, 만들어진 파일을 측정했습니다.

| | 정답 | 에이전트가 쓴 양 | 걸린 시간 |
|---|---|---|---|
| FFmpeg만 | 72번 중 70번 | 20,129 토큰 | 3분 32초 |
| ffmpeg-skill 4.40 | 72번 중 67번 | 24,666 토큰 | 5분 30초 |
| **ffmpeg-skill 5.0** | **72번 중 72번** | **6,157 토큰** | **2분 16초** |

[측정 방법](README.md#why-not-let-the-agent-write-ffmpeg-itself)

전체 문서는 [영어판](README.md)에 있습니다. 이 번역은 아직 원어민의 검토를 받지 않았습니다. 어색하거나 틀린 곳이 있으면 알려 주세요.

[MIT](LICENSE)
