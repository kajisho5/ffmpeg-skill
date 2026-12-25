<!-- short -->
<p align="center">
  <a href="https://kajisho5.github.io/ffmpeg-skill/"><img src="brand/hero.webp" width="960" alt="ffmpeg-skill 5。“Say what should change.”为 AI 智能体准备的视频剪辑工具。夜晚的港口，湿润的石板上立着一个由 120 片透明玻璃组成的数字 5，一片接一片，就像视频由一帧帧画面叠成。一道绿色激光穿过所有玻璃。"></a>
</p>

<h1 align="center">让你的 AI 智能体剪辑视频</h1>

<p align="center">
  你说要改什么，一条命令、一次编码就完成，并检查生成的文件。<br>
  <sub>在你自己的电脑上运行 · 只需要 FFmpeg · 无需账号和 API 密钥，不上传任何内容</sub>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README.ja.md">日本語</a> · <b>简体中文</b> · <a href="README.ko.md">한국어</a> · <a href="README.pt-BR.md">Português</a></p>

```bash
npx ffmpeg-skill setup
```

这条命令会把 skill 放到你电脑上的智能体（Claude Code、Cursor、Codex、Gemini CLI、GitHub Copilot、OpenCode、Muse Code）查找的位置；如果没有 FFmpeg，也会一并安装。然后直接告诉你的智能体：

> 把 talk.mp4 做成一条 Short，标题是“说出要改什么”。

智能体只需要调用一次：

```bash
ffmpeg-skill make short talk.mp4 --title "说出要改什么"
```

<p><img src="brand/short.png" alt="与视频一起生成的图片。之前：1280×720 的横屏画面，13.0 秒，保留的部分被标出。之后：1080×1920 竖屏视频中的两个瞬间，5.6 秒，正在说的词以黄色显示。"></p>

## 三个命令

- **`edit`**：说出要改的地方，想提多少要求都可以。
  `ffmpeg-skill edit talk.mp4 -o out.mp4 --from 0:15 --to 0:25 --frame 9:16 --captions auto --lufs -14`
- **`make short`**：把一段讲话变成竖屏短视频：去掉停顿，让人脸保持在画面内，并加上逐词显示的字幕。
- **`review`**：在浏览器里自己动手：划掉一个词，视频就在那里剪掉。

要根据讲话内容生成字幕，或去掉“嗯”“呃”这类口头语，需要先选好由谁来听，只需选一次：

- **Whisper small**：程序自己运行，不需要 Python。`npx ffmpeg-skill setup speech`（250 MB）
- **你喜欢的语音识别程序**：例如 whisper.cpp、faster-whisper 或 Parakeet，[只需一项设置](docs/listeners.md)

其他功能不需要它也能使用。

## 为什么不让智能体自己写 FFmpeg 命令？

同样的 24 个日常请求，每种方式各做三遍，结果以实际测量生成的文件为准：

| | 正确 | 智能体写出的内容 | 用时 |
|---|---|---|---|
| 只用 FFmpeg | 72 次中 70 次 | 20,129 tokens | 3 分 32 秒 |
| ffmpeg-skill 4.40 | 72 次中 67 次 | 24,666 tokens | 5 分 30 秒 |
| **ffmpeg-skill 5.0** | **72 次全部正确** | **6,157 tokens** | **2 分 16 秒** |

[测量方法](README.md#why-not-let-the-agent-write-ffmpeg-itself)

完整文档请看[英文版](README.md)。这份翻译还没有经过母语者校对，如果发现不自然或错误的地方，欢迎指正。

[MIT](LICENSE)
