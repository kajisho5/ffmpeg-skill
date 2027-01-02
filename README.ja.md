<p align="center">
  <a href="https://kajisho5.github.io/ffmpeg-skill/?lang=ja"><img src="brand/hero.webp" width="960" alt="ffmpeg-skill 5。「Say what should change.」（どう変えたいかを言うだけ）。AIエージェントのための動画編集。夜の港の濡れた石畳に、透明なガラス120枚を重ねた「5」が立つ。動画がコマの重なりでできているのと同じ形で、全部を緑のレーザーが貫いている。"></a>
</p>

<h1 align="center">AIエージェントのための動画編集</h1>

<p align="center">
  どう変えたいかを言うだけ。1つのコマンドが1回の書き出しで仕上げ、できたファイルを自分で確かめます。<br>
  <sub>基本の編集は手元の FFmpeg で実行 · アカウントも API キーも不要</sub>
</p>

<p align="center">
  <a href="https://www.npmjs.com/package/ffmpeg-skill"><img src="https://img.shields.io/npm/v/ffmpeg-skill?color=07111C&labelColor=07111C&label=npm" alt="npm のバージョン"></a>
  <a href="https://www.npmjs.com/package/ffmpeg-skill"><img src="https://img.shields.io/npm/dm/ffmpeg-skill?color=07111C&labelColor=07111C" alt="npm の月間ダウンロード数"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-07111C?labelColor=07111C" alt="MIT ライセンス"></a>
  <a href="https://github.com/sponsors/kajisho5"><img src="https://img.shields.io/badge/sponsor-%E2%99%A5-07111C?labelColor=07111C&logo=githubsponsors&logoColor=2CE683" alt="スポンサーになる"></a>
</p>

<p align="center">
  <a href="https://trendshift.io/repositories/211415"><img src="https://trendshift.io/api/badge/repositories/211415" alt="Trendshift の kajisho5/ffmpeg-skill: GitHub Trending の「今日のリポジトリ」" width="200" height="44"></a>
  &nbsp;
  <a href="https://www.star-history.com/kajisho5/ffmpeg-skill"><img src="https://api.star-history.com/badge?repo=kajisho5/ffmpeg-skill&type=rank" alt="Star History: GitHub 全体での順位" height="44"></a>
</p>

<p align="center"><a href="README.md">English</a> · <b>日本語</b> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.ko.md">한국어</a> · <a href="README.pt-BR.md">Português</a></p>

`npx` には Node.js 18 以上が必要です。単体版での基本編集には Node.js は不要です。
**出所不明の素材は、情報を調べる前に[実行環境を隔離](SECURITY.md#untrusted-uploads)してください。**
自分で撮った動画など、信頼できる素材なら隔離は不要です。多くのLinuxでは、グラフィックカード（`--hw`）を使うときを除き、FFmpegが自分の作業のファイルしか読み書きできず、ネットにも出られないように[自動で閉じ込めます](SECURITY.md#ffmpeg-shut-in)。ただし、実行環境の隔離の代わりにはなりません。外部エンジンやレンダラー、クラウド型エージェントを使うときは[データの取り扱い](PRIVACY.md)を確認してください。

```bash
npx ffmpeg-skill setup
```

お使いのエージェント（Claude Code、Cursor、Codex、Gemini CLI、GitHub Copilot、OpenCode、Muse Code）がスキルを探す場所に入れ、FFmpeg がなければそれも入れます。あとはエージェントに頼むだけです。

話した言葉から字幕を作ったり、「えー」を消したりするには、聞き取り役が必要です。最初に1回だけ、どちらかを選んでください。

- **Whisper small**：本体で動かします。Pythonは要りません。`npx ffmpeg-skill setup speech`（250 MB）
- **好きな聞き取りソフト**：whisper.cpp、faster-whisper、Parakeet など。[設定1つ](docs/listeners.md)で使えます。

聞き取り以外は、これがなくても全部使えます。

**新しいバージョンにする：** `ffmpeg-skill update`。エージェントに頼んでも同じです。本体と説明書はまとめて入れ替わり、途中で失敗したら全部元のままです。`update --rollback` で前のバージョンに戻せます。`update --auto on` にすると、ffmpeg-skillを使ったときに、1日1回ほど自動で新しくなります（自分でオンにするまでは動きません。CIと、`FFMPEG_SKILL_ROOTS` でフォルダを限っているときも動きません）。

<details>
<summary>シェルを持たないアプリで使うとき（MCP サーバー）</summary>

```json
{"mcpServers": {"ffmpeg-skill": {
  "command": "npx", "args": ["-y", "ffmpeg-skill", "mcp"],
  "env": {"FFMPEG_SKILL_ROOTS": "/Users/me/Movies"}}}}
```

ツールは4つ（`edit`、`make_short`、`look`、`tool`）で、一覧は全部で1,000トークン未満です。`FFMPEG_SKILL_ROOTS` は、読み書きしてよいフォルダの指定です。書かなければ、どこでも使えます。

</details>

## 5.6で加わったこと

[1台のカメラで撮った対談](docs/interview.md)では、人物の位置と発話区間か話者分離の結果を渡すと、切り替え案を確認してから書き出せます。
複数の元動画をつないだ時刻に合わせた字幕には `--caption-clock source` を指定します。[旧コマンド対応表](docs/legacy-commands.md)には、従来のツールが必要な操作も記載しています。

話の冒頭はテイク2、答えはテイク1から。文字起こしで言い直しを比べ、強調したい言葉に合わせて文字や効果音を入れ、完成映像でつなぎ目を確認できます。video-useの制作手順を[複数テイクの編集](docs/takes.md)としてRust本体に取り込みました。

**これまで別々のリポジトリで公開してきた自作の19個のスキルを、この1つにまとめました。** 字幕、色、音、文字起こし、サムネイル、納品前の検査など、[多くの機能が最初から入っています](docs/changes-5.6.md#the-19-skills)。カメラ間の色合わせ、見本に合わせた音の補正、字幕の組版、OTIOの受け渡しもできます。もとのスキルのどの命令がどれになったか、まだもとのスキルが必要なものはどれかは、[対応表](docs/legacy-commands.md)にあります。対応する操作は `ffmpeg-skill contract --json` で確認できます。外部モデルや描画ソフトは必要な機能を使うときだけ導入します。

## 言えば、できている

緑の線の左が手元の動画、右ができあがりです。

<table>
<tr><td width="50%"><img src="brand/example-1.jpg" alt=""><br><b>「間を詰めて、縦にして、字幕を付けて」</b></td><td width="50%"><img src="brand/example-2.jpg" alt=""><br><b>「この人を港の前に立たせて」</b></td></tr>
<tr><td width="50%"><img src="brand/example-3.jpg" alt=""><br><b>「くすんでいるから、色を出して」</b></td><td width="50%"><img src="brand/example-4.jpg" alt=""><br><b>「これを1本にまとめて、題は The boat」</b></td></tr>
</table>

1つ目で、エージェントが打つのは1回だけです。

```bash
ffmpeg-skill make short talk.mp4 --title "Say what should change"
```

返ってくる答えは、これだけです。

```
talk_short.mp4
1080x1920, 5.6 s, all 7 checks passed
took out 7.4 of 13.0 s: 5 ums and the pauses
face in the frame in 28 of 28 looks
2 captions from whisper small
title over the first seconds
loudness -14.1 LUFS
before and after: talk_short.png
```

<p><img src="brand/short.png" alt="動画と一緒に書き出される1枚。左が使う前: 1280×720、13.0秒の横長の画面で、残した範囲が黄色い枠で囲まれている。右が使った後: 1080×1920、5.6秒の縦長の画面が2つ、話している言葉だけが黄色い。下の帯は、残した部分と取った部分。"></p>

だれも話していないところを見つけて詰め、話している人を縦の枠に収め続け、言葉を話すのに合わせて出し、音量をアプリの基準にそろえ、最後にできたファイルを測ります。上の1枚は毎回一緒に書き出されるので、何をしたのかがひと目で分かります。

## コマンドは3つ

### `edit`: どう変えたいかを言う

注文は1回の呼び出しに、好きな順で、いくつでも書けます。いくつ頼んでも、映像を書き出すのは1回です。

```bash
ffmpeg-skill edit talk.mp4 -o out.mp4 --from 0:15 --to 0:25 \
  --frame 9:16 --captions auto --logo logo.png --lufs -14
```

| したいこと | 書くこと |
|---|---|
| 一部だけにする、一部を抜く | `--from 0:10 --to 0:40` · `--last 5` · `--only 0:05-0:09,1:00-1:04` · `--cut 12-15` |
| 何本かをつなぐ | `edit a.mp4 b.mp4@5-12 -o out.mp4`。`--crossfade 1` で溶けるようにつながる |
| 形を変える（顔を追う。何人かいれば、いちばん大きく映っている人） | `--frame 9:16` · `1:1` · `4:5`。全体を残すなら `--bars` か `--fit blur`。顔ではなくここを、なら `--focus left` · `350,360`。4秒から別の所を見せるなら `--bars --focus right@4` · `all@4-6` |
| 出す場所に合わせる | `--for tiktok` · `reels` · `shorts` · `x` · `linkedin` · `youtube` |
| 文字を載せる | `--captions subs.srt` · `--captions auto` · `--title "..."` · `--text "アンナ@1-4"` · 縦書き `--text-vertical` · `--logo logo.png --logo-size 10%` |
| 緑の背景から抜いて、別の景色の前に | `--behind harbour.mp4`。写真でもよい |
| 音を変える | `--lufs -14` · `--clean`（うなりと雑音を取る） · `--music song.mp3` · `--audio new.wav` · `--gain 6` · `--sound-delay 0.2` · `--mute` |
| 間を詰める、「えー」を抜く、速さ、フェード | `--no-pauses` · `--no-ums` · `--trim`（前後の無音だけ） · `--speed 2` · `--fade 1` |
| 明るさや色 | `--brightness +10%` · `--contrast +10%` · `--saturation -20%` · `--grayscale` |
| 章とタグ | `--chapters "0:00 はじめに, 0:20 本題"` · `--tag artist=Anna` · `--no-tags` |
| 小さくする | `--max-mb 10` · `--smaller` · `--size 720p` |
| 動画以外にする | `-o clip.gif` · `-o sound.mp3` · `-o frame.jpg --at 4` · `-o talk.srt`（話した言葉） |

全部の一覧は `ffmpeg-skill edit --help` にあります。

長い動画の中を探すときは `ffmpeg-skill look talk.mp4 --strip`。全体が1枚の絵になり、場面が変わる時刻も返ります。
`look talk.mp4 --lines talk.srt` なら、せりふ1つにつき1コマを、文字と並べて1枚にします。

字幕の仕上げを別の編集ソフトでするときは `ffmpeg-skill caption talk.mp4 --srt talk.srt --captions-only`。字幕だけの動画を、
背景なし（`.mov`、`.webm`）かグリーンバック（`--captions-only green`）で書き出します。読み上げた台本があれば
`caption talk.mp4 --script talk.txt`。表記は台本どおり、タイミングは声に合わせた字幕になります。「ない」が台本か声の
片方にしかない所は、字幕を声に合わせ、場所を知らせます。`--spoken-only` を付けると、声に出していない言葉は1語でも字幕に出ません。`--write-words words.json` を付けると、聞こえた言葉・台本の言葉・字幕の言葉を1語ずつ残せます。
ショート動画なら `ffmpeg-skill make short talk.mp4 --script talk.txt`。字幕が台本どおりになり、2回言ったせりふは最後のテイクだけが残ります。

歌のときは `ffmpeg-skill caption song.mp4 --lyrics words.txt --karaoke`。歌詞が、**歌っている声に合わせて1文字ずつ**光ります（英語は単語ごと）。音楽から歌声だけを取り出して
合わせるので、ネットには何も送りません。`--animate beat` で文字が拍に合わせて弾みます。時刻がずれているかもしれない行は、名前を挙げて
知らせます。最初に1回だけ `ffmpeg-skill setup lyrics`（445 MB）が要ります。[書き方と正確さ（英語）](docs/lyrics.md)

公開する前に隠したいものがあるときは `ffmpeg-skill redact talk.mp4 --faces`。全員の顔を追いかけてモザイクをかけ、隠した所を
並べた確認用の絵も書き出します。`--list-faces` で顔に番号が付き、`--except 2` でその人だけ残せます。`--words "山田, 090"` は
その言葉にピー音をかぶせ、`--captions talk.srt` を足すと字幕も伏せ字にします。後ろ姿、横顔、半分隠れた顔や、別の言葉に
聞き取られた名前は見落とすことがあります。公開する前に、必ず見て聞いて確かめてください。

### `make short`: 話している動画を、見てもらえる1本に

出す場所の上限より長いときは、何も書き出さずに、話した文を番号付きで返します。エージェントは残す文を選んで、もう一度呼びます。

```
$ ffmpeg-skill make short talk.mp4 --max-seconds 8
1 (1.7 s) Hey, hello there.
2 (1.6 s) Well, good morning.
3 (1.5 s) Hope you're having a good day.
4 (3.2 s) Artificial intelligence is changing how we work with video.
5 (2.7 s) Today, we'll look at three practical examples.
6 (5.4 s) The first thing that matters is looking closely at your footage.
without its pauses this is 20.7 s and may be 8 s: name the sentences to keep
ffmpeg-skill make short talk.mp4 --keep NUMBERS
```

字幕は、話した言葉から、話した言語のまま作ります。これには音声認識のモデルが要るので、最初に1回だけ `ffmpeg-skill setup speech` を実行してください（250 MB）。なくても動画はでき、何が足りないかを伝えます。whisper.cpp、faster-whisper、Parakeet など、別の聞き取りソフトを使いたいときは、[設定1つ](docs/listeners.md)で差し替えられます。

### `review`: 自分の手で直す、最後に決める

```bash
ffmpeg-skill review talk.mp4
```

<p><img src="brand/review.jpg" alt="ブラウザの編集画面。左に話した言葉が並び、1つに取り消し線が引かれている。中央に字幕付きの縦長の映像、右に字幕、題、間、枠、音量の設定。下のタイムラインでは、残した部分が黄色い枠で囲まれている。"></p>

ブラウザで開きます。言葉を消すと、そこで映像が切れます。題を打つ、枠を動かす、色を選ぶ。どれもその場で見えます。**書き出す** を押せば、エージェントもトークンも使わずにファイルができます。

あとで1か所だけ直せるようにするには、`--record` を付けます。どこをなぜ切ったか、字幕、検査の結果を、動画の隣のファイルに残します。
`ffmpeg-skill record talk_short.record.json` で、普通の言葉で読めます。

```bash
ffmpeg-skill make short talk.mp4 --from-record talk_short.record.json --fix "聞こえた言葉=正しい言葉" -o fixed.mp4
```

これで直るのはその言葉だけです。切る場所も、音も、ほかの字幕もそのままです。記録にフォルダーの場所は入りませんが、話した言葉と顔の位置は入ります。

確認用の HTML を作るには `make short` に `--page --json` を付けます。共有前に `page_media.embedded` を確認してください。
`true` の場合は、**カットで除いた部分を含む元動画全体**のプレビューが埋め込まれます。確認した人は変更内容を1行で返せます。
元動画が300秒を超える場合やプレビューの作成に失敗した場合は、`page_media.required_source` が示す位置に元ファイルが必要です。
相対パスならフォルダー構成を保ってください。絶対パスはその場所を参照できる環境でだけ使えます。完成動画は常に別ファイルです。[共有時の注意](PRIVACY.md)

エージェントが画面で質問することもできます。冒頭をどうするか決めきれないとき、候補を2つか3つ、1つの画面に並べます（`review --ask`）。
再生して選ぶと、その答えで続きを作ります。選ぶまで書き出しはしません。「おまかせ」もいつでも選べます。

発言の下にある **元** の時刻を押すと、収録時の映像に移動します。**カット時刻をコピー** で、各区間の元動画と編集後の開始・終了時刻を取得できます。いずれもファイル先頭からの経過時間です。
**間を個別に調整** で、残したい間だけ元に戻せます。タイムラインの **ここだけ** は手動カットを解除し、選択した区間を残します。
中国語の長い文は文番号を保って複数の行に分けます。校正済みの字幕を使う場合は `ffmpeg-skill review talk.mp4 --captions corrected.srt --language zh` を実行します。

**中国語の専門用語を手元で照合**できます。`terms.txt` に `口播素材` と `改到滿意` を1行ずつ UTF-8 で保存し、
`ffmpeg-skill review talk.mp4 --language zh --glossary terms.txt` を実行します。
「口播素菜」に対して「口播素材」が候補に出たら「元」で音声を確認し、「採用」で字幕だけを直せます。自動置換はしません。
[照合の条件と検証方法（英語）](docs/mandarin.md)

## 「たぶんできた」で終わらせない

書き出したファイルは、必ずもう一度開いて測ります。大きさと形、長さ、コマ数、音があるか、音量は合っているか、頼んだ上限に収まっているか。うまくいかなかったことを先に伝え、測れなかったことは「測れなかった」と書きます。すでにあるファイルを置き換えるのは `--overwrite` と書いたときだけで、元の動画には触りません。

## AIにFFmpegを直接書かせるのと、何が違う？

直接書かせてもできます。違うのは手間です。よくある編集の依頼24件を、3つのやり方で3回ずつ頼みました。採点はできたファイルを測って行い、AIの報告は見ていません。

| | 正解 | AIが書いた量 | かかった時間 | コマンド |
|---|---|---|---|---|
| FFmpegだけ | 72件中70件 | 20,129トークン | 3分32秒 | 39回 |
| ffmpeg-skill 4.40 | 72件中67件 | 24,666トークン | 5分30秒 | 51回 |
| **ffmpeg-skill 5.0** | **72件中72件** | **6,157トークン** | **2分16秒** | **27回** |

<sub>24件を続けて行ったときの平均です。小さくて安いモデルを使い、3つのやり方を同じマシンで同時に動かしました（2026年12月23日）。依頼は5.0より前からあるもので、開発中も中身を知っていました。採点したのは大きさ・長さ・形式・音や映像の有無で、中身まで見たのは一部です。5.6.12からは映像と音の中身も見ます（無音を切る依頼だけは、音と長さを見ます）。ただし、この表はその採点では測り直していません。
[依頼の内容と採点の方法](benchmarks/three_ways.py) · [1回ごとの結果](benchmarks/results/2026-12-23.json)</sub>

**いちばん小さいモデルでも。** Claude Haiku 4.5（effort medium）に、入れたスキルだけを渡して3つの依頼をしました。頼んだ16件のうち、5.8.0では13件、5.11.0では15件、5.13.0と5.14.0では16件全部ができました（それぞれ1回の結果）。[グラフと、全部の命令・回答](benchmarks/small-models/README.ja.md)

### 4.x からどれくらい速くなったか

3つのバージョンに、同じ動画で同じ仕事をさせた時間です。プロセッサは4コア、3回ずつの真ん中の値。動画は65秒の話し動画（1920x1080）、いちばん上の行はその8秒（2560x1440）、「短い動画」は5秒（640x360）です。

<!-- speed: written by tests/readme.py from benchmarks/speed.json -->

| | 4.40 | 5.0 | 5.5 | 4.40から |
|---|---|---|---|---|
| 最初は全体、4秒から寄る | 19.7秒（5回） | 6.1秒（3回） | **2.1秒（1回）** | 9.5倍 |
| カット・縦型・字幕・音量をまとめて | 90.7秒（3回） | 18.6秒（1回） | **18.3秒（1回）** | 5.0倍 |
| 音量をそろえる | 17.7秒 | 5.1秒 | **4.8秒** | 3.7倍 |
| 間を詰める | 45.8秒 | 17.1秒 | **17.3秒** | 2.6倍 |
| ショート用の縦型にする | 74.8秒 | 33.0秒 | **31.8秒** | 2.4倍 |
| 30秒を1コマ単位で切り出す | 27.5秒 | 11.8秒 | **10.9秒** | 2.5倍 |
| 字幕を画面に載せる | 59.5秒 | 31.3秒 | **31.8秒** | 1.9倍 |
| 場面の一覧を1枚に | 4.8秒 | 3.0秒 | **3.0秒** | 1.6倍 |
| 音を大きくする（短い動画） | 0.87秒 | 0.80秒 | **0.43秒** | 2.0倍 |
| 切り抜く（短い動画） | 1.24秒 | 1.11秒 | **0.79秒** | 1.6倍 |

<!-- /speed -->

長い書き出しにかかる時間は、5.0と5.5で同じです。そこで働いているのは FFmpeg だからです。5.0のあとに減ったのは、そのまわりの時間と、呼び出しの回数です。`edit` で作った動画をもう一度 `edit` すると、結果が同じになるときは、全部を1回で済ませる命令を教えます。

`make short` で作った動画の題や字幕の言葉を直すときは、変わった区間だけを作り直します。24秒が6秒になりました。[自分で測る](benchmarks/speed.py)

## 中身

プログラムは1つです。目（顔を見つける）、耳（話している場所が分かり、モデルがあれば言葉も分かる）、文字（フォントがある文字なら何語でも）を自分で持っています。基本の編集には FFmpeg と ffprobe 6.1 以上が必要です。Python や GPU がなくてもオフラインで使えます。追加モデルや外部レンダラーには個別の動作条件があります。

<details>
<summary><b>ほかに41個の道具</b>（1つのことを、細かく正確に決めたいとき）</summary>

使い方は `ffmpeg-skill 名前 --help` で出ます。

| | |
|---|---|
| `audio` | 声の雑音取り、BGM、音量の変化、フェード、左右、チャンネル |
| `background` | 1色やグラデーションの背景。透明もできる |
| `batch` | フォルダの全ファイルに同じ手順。2回目は変わった分だけ |
| `broll` | 別の映像に切り替えて戻る。元の時間はずれない |
| `caption` | SRT、ASS、文章、話し声から字幕。焼き込み、トラック、動き付き |
| `check` | 出す場所や自分の条件を満たすか: 長さ、形、大きさ、音量 |
| `color` | 明るさ、コントラスト、色温度、カーブ、LUT、HDR から SDR |
| `crop` | 画面の四角い一部だけを残す |
| `cropdetect` | 黒い帯を見つけ、それを除いた範囲を出す |
| `cut` | 1か所や何か所かを残す。できるときは再圧縮なし。時刻、拍、言葉で |
| `deinterlace` | インターレースの映像をなめらかに |
| `denoise` | 映像のざらつきを減らす |
| `export` | 納品用のファイル: 出す場所、コーデック、大きさの上限 |
| `fit` | 大きさ、形、長さを変える: 切り抜き、帯、ぼかし、ズーム、回転 |
| `freeze` | 1コマを何秒か止める |
| `graphics` | 題、名前、章、カウントダウン、進み具合の帯を描いて動かす |
| `grid` | 何本かを1つの画面に並べる |
| `insert` | 写真を動画に。ゆっくり寄る、流れる |
| `join` | つなぎ目の効果付きで順につなぐ。大きさ、コマ数、音もそろえる |
| `look` | 動画に何が映っているかを1枚の絵にする |
| `loop` | 決めた回数や長さまで繰り返す。往復、継ぎ目なし |
| `loudness` | 音量を2回通しで合わせる（EBU R128）。測るだけもできる |
| `metadata` | 章、題名、作者などの情報。再圧縮なし |
| `multicam` | 何台かのカメラを音で合わせて切り替える |
| `overlay` | ロゴ、文字、別の動画を重ねる。グリーンバック |
| `pad` | 前後に黒と無音を足す |
| `probe` | ファイルの中身: 長さ、大きさ、コーデック、色、キーフレーム |
| `proxy` | 作業用の小さな写し |
| `redact` | 顔、言葉、四角い範囲を隠す |
| `render` | 編集全体を1つのファイルに書いて仕上げる |
| `report` | 納品の記録ページ: 前後、音量、確認、コマンド |
| `reverse` | 音も一緒に逆再生 |
| `scenes` | 場面の変わり目、盛り上がり、話し声、拍を見つける |
| `sequence` | 番号付きの画像を動画に |
| `silence` | 無音と「えーと」を取る。一覧だけも出せる |
| `speedramp` | 1本の中で速さを変える |
| `sphere` | 360度動画から平らな画面を切り出す |
| `stabilize` | 手ぶれを抑える |
| `straighten` | 傾きを好きな角度で直す |
| `sync` | 2つの録音を音で合わせる |
| `verify` | 自分の素材で道具を一通り試す |
| `waveform` | 音を波形やスペクトルの動く絵に |

</details>

## 4.x から来た人へ

| | 4.x | 5.0 |
|---|---|---|
| 動かすのに要るもの | Python 3.10 と FFmpeg | FFmpeg |
| 注文が5つある依頼 | 道具を5つ、またはプロジェクトファイル | `edit` 1回、書き出しも1回 |
| エージェントが最初に読む量 | 15,475文字 | 14,667文字 |
| レビューページ | できたファイルを見て、メモを書く | その場で編集して、ファイルまで作る |
| 縦長の枠 | 真ん中、または自分で渡した位置 | 顔を追う |
| 話し声からの字幕 | 音声認識を自分で入れる | `setup speech` |

41個の道具は同じ名前のまま残っています。`python3 scripts/cut.py in.mp4 --start 5` は`ffmpeg-skill cut in.mp4 --start 5` になりました。ほかの違いは [docs/changes-5.0.md](docs/changes-5.0.md)（英語）に1つずつ書いてあります。

## Halfdesk のデスクトップアプリ

https://github.com/user-attachments/assets/c7bc958c-5f8d-4d01-b463-31cec1891d79

ターミナルよりウィンドウで使いたい方へ。[Halfdesk](https://halfdesk.io/suites/transcript-cutter?ref=repo-ffmpeg-skill) の Transcript Cutter は、`ffmpeg-skill` 4.40 の手法をもとにした、無料のサードパーティー製デスクトップアプリです。文字起こしの行を消して動画を切り、構図と音を整えて、プラットフォームごとに確認済みのファイルを1つ作ります。

[![Add to Halfdesk](https://halfdesk.io/add-to-halfdesk.svg)](https://halfdesk.io/add/transcript-cutter)

## もっと知る

- [skills/ffmpeg-skill/SKILL.md](skills/ffmpeg-skill/SKILL.md): エージェントが読むのはこれだけ
- [CONTRIBUTING.md](CONTRIBUTING.md) と [SECURITY.md](SECURITY.md)（英語）
- 元になった考え方: Kajiyama, S. (2026). *What Is Verification-Driven Coding? A Discipline for Not Trusting Generation.*Zenodo. [doi.org/10.5281/zenodo.23720216](https://doi.org/10.5281/zenodo.23720216)

役に立ったら、[GitHub Sponsors](https://github.com/sponsors/kajisho5) で開発を支えられます。

[MIT](LICENSE)。FFmpeg は別のプログラムとして動き、[固有のライセンス](https://ffmpeg.org/legal.html)があります（x264 や x265 を含むものは GPL）。画像の人物は AI が作った映像で、実在しません。
