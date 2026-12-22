<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/logo/ffmpeg-skill-horizontal-on-dark.svg">
    <img src="brand/logo/ffmpeg-skill-horizontal.svg" height="72" alt="ffmpeg-skill">
  </picture>
</p>

<p align="center"><b>コーディング AI に、動画編集ソフトを。</b><br>
Claude Code、Cursor、Codex など MCP クライアントが、手元の FFmpeg で映像を編集し、できたファイルを自分で確かめます。<br>
クラウド不要 · API キー不要 · Python の標準ライブラリだけ<br>
<a href="SECURITY.md#what-you-install-and-what-it-touches">何がインストールされ、何に触れるか</a></p>

<p align="center">
  <a href="https://kajisho5.github.io/ffmpeg-skill/?lang=ja"><b>ウェブサイト</b></a> ·
  <a href="#quick-start"><b>クイックスタート</b></a> ·
  <a href="docs/use-cases/README.md"><b>使い方の例</b></a> ·
  <a href="docs/demos.md">デモ</a> ·
  <a href="#tools">ツール</a> ·
  <a href="#mcp">MCP</a> ·
  <a href="https://www.npmjs.com/package/ffmpeg-skill">npm</a>
</p>

<p align="center">
  <a href="https://github.com/kajisho5/ffmpeg-skill/actions/workflows/ci.yml"><img src="https://github.com/kajisho5/ffmpeg-skill/actions/workflows/ci.yml/badge.svg" alt="tests"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/kajisho5/ffmpeg-skill"><img src="https://api.scorecard.dev/projects/github.com/kajisho5/ffmpeg-skill/badge" alt="OpenSSF Scorecard"></a>
  <a href="https://www.npmjs.com/package/ffmpeg-skill"><img src="https://img.shields.io/npm/v/ffmpeg-skill" alt="npm"></a>
  <a href="https://www.npmjs.com/package/ffmpeg-skill"><img src="https://img.shields.io/npm/dm/ffmpeg-skill" alt="npm の月間ダウンロード数"></a>
  <a href="#ffmpeg-compatibility"><img src="https://img.shields.io/badge/ffmpeg-6.1%20%7C%207.1%20%7C%208%20%7C%209%20tested-orange" alt="FFmpeg 6.1、7.1、8、9 を CI でテスト"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="MIT"></a>
  <a href="https://github.com/sponsors/kajisho5"><img src="https://img.shields.io/badge/sponsor-%E2%9D%A4-ea4aaa?logo=githubsponsors" alt="スポンサー"></a>
</p>

<p align="center">
  <a href="https://kajisho5.github.io/ffmpeg-skill/?lang=ja"><img src="brand/og.png" width="720" alt="ffmpeg-skill v4: 編集し、測り、届ける。ローカルの FFmpeg ツール 41 個、うち 12 個が stable。作業はエージェントが行います。final.mp4 の測定結果のカード: 59.98 秒、1080x1920、30 fps、-14.0 LUFS、確認済み。"></a>
</p>

<p align="center">
  <a href="#quick-start"><img src="brand/button-install.svg" height="56" alt="インストール: npx ffmpeg-skill setup"></a>
  &nbsp;
  <a href="https://kajisho5.github.io/ffmpeg-skill/?lang=ja#showcase"><img src="brand/button-demos.svg" height="56" alt="デモを見る"></a>
</p>

<p align="center"><a href="README.md">English</a> · <b>日本語</b> · <a href="https://kajisho5.github.io/ffmpeg-skill/?lang=ja">日本語（サイト）</a></p>

<p align="center"><b>使い方の例（頼み方から確認まで、英語）:</b> <a href="docs/use-cases/vertical-short.md">字幕つきの縦型ショート</a> · <a href="docs/use-cases/audiogram.md">ポッドキャストをオーディオグラムに</a> · <a href="docs/use-cases/phone-clip.md">スマホの動画を整える</a> · <a href="docs/use-cases/cut-down.md">長い収録を短く詰める</a> · <a href="docs/use-cases/platforms.md">1 本のマスターを各プラットフォームへ</a> · <a href="docs/use-cases/two-cameras.md">2 台のカメラで撮った講演</a></p>

この README は [README.md](README.md)（英語）の日本語訳です。見出し、コマンド、オプションやファイルの名前、ツールの数は、英語版と同じかをテストで確かめています（`tests/test_contract.py`）。食い違いがあれば英語版が正です。開発者向けの「Development」の節は英語版だけにあります。

```bash
npx ffmpeg-skill
```

<table>
  <tr>
    <td width="50%"><img src="docs/demos/captions_pop_karaoke.gif" alt="カラオケ風に色が移るアニメーション字幕"><br><sub><code>caption.py --animate pop --karaoke</code></sub></td>
    <td width="50%"><img src="docs/demos/reframe_crop.gif" alt="16:9 を 9:16 に切り抜いた例"><br><sub><code>fit.py --aspect 9:16 --fit crop</code></sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/demos/silence_removal.gif" alt="無音を取り除き、タイムラインが短くなった例"><br><sub><code>silence.py --threshold -35</code></sub></td>
    <td width="50%"><img src="docs/demos/loudness.gif" alt="ラウドネスをそろえる前と後の波形"><br><sub><code>loudness.py -I -14 --tp -1</code></sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://kajisho5.github.io/ffmpeg-skill/?lang=ja#showcase"><img src="site/media/showcase_talk_ja.jpg" width="720" alt="講演の映像を、左にスライド、右に話し手を並べたレイアウトにした例"></a><br>
  <sub>頼むだけで編集した 12 本のクリップ: 色、スローモーションと縦型への切り抜き、スライドを並べた講演とそこから作った字幕つきショート、無音の削除、グリーンバックの合成、水平線の補正、スマホで撮った 3 本（手ぶれ補正、暗い夜景を明るくしてノイズ除去、60 fps をスローに）。<a href="https://kajisho5.github.io/ffmpeg-skill/?lang=ja#showcase">見る</a>（英語と日本語）· <a href="docs/showcase.md">頼んだ内容と実際のコマンド</a>。9 本は Google Veo による AI 生成、3 本はスマホで撮ったものです。</sub>
</p>

<a id="review-page"></a>

### レビューページ

編集のあと、エージェントにレビューページを頼むか（「レビューページを見せて」）、自分で `npx ffmpeg-skill review project.json --result run.json` を実行します（チェックアウトからなら `python3 scripts/_review.py`）。ローカルの HTML ファイルが 1 つできます。素材、各手順とその検査、プラットフォームのセーフエリアを重ねたスマホ枠の中の仕上がり、タイムラインが並びます。クリップや字幕の番号を押し、直したいことを書くと、エージェントへの指示文ができるので、それをコピーしてエージェントに戻します。何もアップロードされません。ページは英語、日本語、韓国語、中国語に対応しています。

1 回の確認で何か所でも印を付けられます。押した番号はそれぞれ同じ指示文の 1 行になるので、全部の箇所に印を付けてからまとめてコピーできます。ページは 1 回の実行の結果を写したもので、ひとりでには更新されません。エージェントが作り直したら、新しい結果からページを作り直します（`--overwrite` で同じフォルダに上書きします）。書きかけの指示文は開いているページの中にしかないので、作り直す前にコピーしてください。ビューアは、レンダーした出力ファイルそのものを再生します。タイムラインのトラックは静止画と波形で、ブラウザの中で重ね合わせはしないので、トラックが増えてもプレビューは重くなりません。

<p align="center">
  <a href="https://kajisho5.github.io/ffmpeg-skill/?lang=ja#review"><img src="site/media/review_ja.png" width="820" alt="レビューページ: 左に素材と作業の手順、中央に素材のフレームとタイムラインつきの縦型の仕上がり、右に選んだ字幕とエージェントへの指示"></a><br>
  <sub>上の講演を縦型ショートにしたもの（AI 生成の映像）をレビューページで開いたところ。</sub>
</p>

左半分が入力、右半分がコマンドの出力です。**[すべてのビフォー・アフターのデモと、それぞれの実際のコマンド →](docs/demos.md)**。どれも `python3 demos/build.py` で作っているので、すべてのフレームを自分で作り直せます。映像は [demos/footage/](demos/footage/README.md) のもので、Google Veo による AI 生成のクリップ（人物も場所も実在しません）と、スマホで撮った数本です。音は合成したもので、いくつかのデモ（HDR10、パノラマ）は合成した映像を使っています。

`ffmpeg-skill` は、Claude Code、Cursor、Codex など `SKILL.md` を読むエージェントのための [Agent Skill](https://docs.anthropic.com/en/docs/agents-and-tools/agent-skills) です。どのツールを動かし、何を報告するかをエージェントに教え、実際の作業を `ffmpeg` / `ffprobe` で行う **41 個のツール** を同梱しています。どのツールも入力を調べてから動き、できないことはエラーで知らせ、書き出したファイルを測ります。できることは、カット、結合、無音の削除、尺と縦横比の調整、字幕とカラオケ、重ね合わせとモーショングラフィックス、HDR → SDR と LUT、音声のクリーンアップと数値で指定するダイナミクス処理、ズレ補正つきの同期、マルチカム、ラウドネス、納品チェック、編集全体をプロジェクトとして書き出す処理、フォルダの一括処理です。どのツールも MCP のツールとして呼べます（クライアントに渡す情報を小さくするため、`tools/list` はふだんコアの 12 個だけを示し、`FFMPEG_SKILL_MCP_FULL=1` で 41 個すべてを示します。どちらでも、すべてのツールが `tools/call` で名前を指定して呼べます）。全体の仕様は、機械で読める契約（contract）にまとめてあります。

`ffmpeg` と `python3` が PATH にあれば動きます。オフラインで、アップロードしたくない映像にも使えます。

- **元のファイルを守ります。** 出力先が入力のファイルと同じなら、エラーにして何も書きません。既存の出力を置き換えるには `--overwrite` が必要です。`batch --watch` のジョブは、前回書き出したファイルが変わっていなければ置き換えることがあります。ドライランのコマンドにある `-y` が効くのは、ツールが出力先を確かめたあとだけです。
- **引数の決まったツールを呼びます。** エージェントは `--aspect 9:16` や `--fit pad` のような名前つきのオプションを渡します。FFmpeg のコマンドとフィルターグラフはツールが組み立てます。
- **編集を確かめます。** ツールは素材と書き出したファイルの両方を調べるので、エージェントは成功を報告する前に、実際の長さ、フレームサイズ、音声を確かめられます。

> **SPEC**（Self-Producing Execution Contract）: 各ツールの `input_schema` は、契約と MCP の
> ツール定義のうち、CLI のフラグと 1 対 1 で一致していなければならない部分です。手書きはせず、
> CLI を定義している `argparse` のパーサーから実行時に作ります。少しでもずれると CI が失敗します。
> → [詳しい説明](#what-is-spec)

---

<a id="standalone-and-in-an-ecosystem"></a>

## 単体で、そしてエコシステムの中で

**単体では**、手元で動く FFmpeg のエンジンです。調べて、編集して、確かめるところまでを `npx ffmpeg-skill` だけで行えます。API キーもアカウントも、ほかのリポジトリも要りません。このページのほかの節はすべて単体で使うときの説明なので、この節の残りは読まなくてもかまいません。

**[kajisho5](https://github.com/kajisho5) の動画制作エコシステムの中では**、このリポジトリは「手」です。ファイルを切り、測り、書き出し、結果を構造化された JSON で返します。どこを切るか、納品物を承認してよいか、どの場面が見どころか、字幕に何と書くかは決めません（利用者の字幕の文は書かれたとおりに焼き込み、収まるように書き換えることはしません）。それを決めるのは、このエンジンを呼び出す側の「頭脳」です。

| やりたいこと | 使うもの |
|---|---|
| ファイルを今すぐ切る、つなぐ、測る、書き出す | **このリポジトリ**（`ffmpeg-skill`）、単体で |
| カット点を決める、納品物を承認する、編集全体を計画する | [`video-production-agent`](https://github.com/kajisho5/video-production-agent) / [`AI-video-production-OS`](https://github.com/kajisho5/AI-video-production-OS) |
| `ffmpeg` のコマンドを書かずに、ワークスペース全体の編集を定義済みの操作で組む | [`video-editing-skill`](https://github.com/kajisho5/video-editing-skill) / [`audio-production-skill`](https://github.com/kajisho5/audio-production-skill) |
| 実際の収録に Remotion のモーショングラフィックス（アニメーション字幕、無音のジャンプカット、音のピークに合わせた動き）を載せる | [`remotion-ffmpeg-skill`](https://github.com/kajisho5/remotion-ffmpeg-skill): そのコンポジションは、長さ、fps、フレーム、無音、シーンの切れ目、音のピーク、ビートをこのリポジトリの `probe.py`、`silence.py`、`scenes.py` から受け取ります。レンダリング結果を `check.py` と `look.py` で確かめ、グラフィックスのレイヤーを `overlay.py` で合成し（`--sparse` モードでは `--place`）、`render.py --template` で書き出します |

エコシステムのほかのリポジトリ（[`media-analysis-skill`](https://github.com/kajisho5/media-analysis-skill)、[`transcription-skill`](https://github.com/kajisho5/transcription-skill)、[`subtitle-skill`](https://github.com/kajisho5/subtitle-skill)、[`thumbnail-skill`](https://github.com/kajisho5/thumbnail-skill)、[`color-grading-skill`](https://github.com/kajisho5/color-grading-skill)、[`motion-graphics-skill`](https://github.com/kajisho5/motion-graphics-skill)、[`qc-skill`](https://github.com/kajisho5/qc-skill)）は、ほかのエージェントフレームワークと同じように、このリポジトリの `contract --json`、各ツールの `--json` 出力、`doctor` を読みます。このリポジトリがそれらを呼ぶことはなく、依存は一方向です。

---

**目次**
[単体で、そしてエコシステムの中で](#standalone-and-in-an-ecosystem) · [なぜ](#why) · [クイックスタート](#quick-start) · [しくみ](#how-it-works) · [設計の原則](#design-principles) · [ツール](#tools) · [音声](#audio-is-a-first-class-input) · [エージェントのために](#built-for-agents) · [FAQ](#faq) · [FFmpeg との互換性](#ffmpeg-compatibility) · [実際の映像でのテスト](#tested-on-real-footage) · [インストール](#install) · [動作環境](#requirements) · [Development（英語）](README.md#development) · [ドキュメント](#docs)

---

<a id="why"></a>

## なぜ

「FFmpeg を知っている」エージェントでも推測はします。フレームレートを決めつけ、コンテナに入らないコーデックを選び、ストリームコピーで済むファイルを再エンコードし、結果を開かずに「できました」と報告します。このスキルは推測をなくします。

- **まず実際のファイルを見る。** どのツールも、動く前に入力を調べます。編集のもとになるのはファイル名ではなく、測った長さ、fps、解像度、色、音声のレイアウトです。エージェントが自分で `probe.py` を動かすのは、その数値で計画を立てるときだけです。
- **シェルの文字列ではなく、決まった引数のツール。** どの操作も、引数の決まったスクリプトです。シェルは通さず、呼び出し側からフィルターグラフも受け取りません。
- **エージェントが読める契約。** `contract --json` は、ツールごとに、何を受け取り、何を書き出し、どの FFmpeg の部品が必要で、結果をどう確かめるかをまとめています。MCP のツール定義もそこから作ります。
- **実行のあとに確かめる。** 書き出した結果を調べ、配信先の仕様と照らし合わせます。映像が変わったときはコンタクトシートにして見ます。
- **ローカルが基本。** クラウドも API キーも Python の依存パッケージもありません。音声認識エンジン（Parakeet か whisper）が入っていれば手元で文字起こしができますが、必須ではありません。使うのは `caption.py --transcribe` と `silence.py --transcribe`（`--filler`、`--sentence-min-silence`、`--sentence-margin-tail` のどれかと一緒に）です。どちらも、すでにある文字起こしを渡して使うこともできます。エンジンが無ければ、推測で進めずにエラーにして、インストール方法を示します。どちらも `--engine` と `--model` を受け取り、`FFMPEG_SKILL_ASR_ENGINE` と `FFMPEG_SKILL_ASR_MODEL` でこのマシンの既定を決められます（たとえば whisper.cpp のそのモデルが入っていれば `large-v3-turbo`。どちらも無ければ auto と `base`）。エンジンはこのマシンで動き、音声はアップロードされません。parakeet-mlx、faster-whisper、openai-whisper は初回の実行時にモデルの重みをダウンロードします（parakeet-mlx の既定は Hugging Face から）。

<a id="paper"></a>

## 論文

このスキルのもとになっているのは、AI エージェントの操作を 1 つずつ検証するという設計の考え方です。詳しくはポジションペーパーにまとめてあります。論文では、ffmpeg-skill 自身も、論文で定義した規律を一部しか満たしていないと評価しています。

Kajiyama, S. (2026). *What Is Verification-Driven Coding? — A Discipline for Not Trusting Generation.* Zenodo. https://doi.org/10.5281/zenodo.23720216

<a id="quick-start"></a>

## クイックスタート

下の手順 0 から 2 は、1 つのコマンドでできます。`npx ffmpeg-skill setup` は、このマシンで見つかったすべてのエージェントにスキルを入れ（`~/.claude`、`~/.cursor`、`~/.codex` または `~/.agents`。どれも無ければ Claude Code）、`ffmpeg` が動かなければ FFmpeg を入れ（`brew install ffmpeg-full`、`winget install --id Gyan.FFmpeg -e` または `sudo apt-get install -y ffmpeg`。実行する前に表示します。`--no-ffmpeg` ならパッケージマネージャーは一切動かしません）、最後に `doctor` を実行してその終了コードを返します。この 3 つのパッケージマネージャーがどれも無いシステムでは、スキルだけを入れ、FFmpeg がまだ無いことを知らせて、0 以外で終わります。Node 16 以上と Python 3.10 以上が必要で、どちらもインストールはしません。

```bash
npx ffmpeg-skill setup
```

同じ手順を 1 つずつ行うと:

```bash
# 0. FFmpeg 本体を一度だけ（Ubuntu/Debian の例。macOS と Windows は下の「インストール」の表に）
sudo apt install ffmpeg

# 1. Claude Code にスキルを入れる（Cursor: --cursor、Codex: --codex、3 つすべて: --all）
npx ffmpeg-skill

# 2. マシンを点検する: ffmpeg、ffprobe、ツールが必要とする FFmpeg のすべての部品
npx ffmpeg-skill doctor

# 3. （エージェントフレームワーク向け）機械が読める契約を読む
npx ffmpeg-skill contract --json | head -40
```

音声からの字幕（`caption.py --transcribe`）には、別に入れる音声認識エンジンが 1 つ必要です。いちばん簡単なのは `pip install faster-whisper` です。初回の実行でモデルをダウンロードし、音声はマシンの外に出ません。エンジンが無くても、ほかの機能はすべて動きます。`doctor` は、無くてもよい項目としてエンジンが無いことを示します。`--transcribe` を使ったときは、対応する各エンジンのインストール方法を示してエラーになります。

インストール済みなら、`npx ffmpeg-skill` をもう一度実行すると `~/.claude/skills/ffmpeg-skill` が新しくなります。コピーは自動では更新されません。

`doctor` 全体の `ok` と、ツールごとの `usable` は意味が違います。`ok` は、*どれか* のツールに必要なものが 1 つでも無ければ false です。フィルターが 1 つ無いだけでも（`subtitles` の無い Homebrew の標準の `ffmpeg`、libvidstab の無いビルドなど）、ほとんどのツールは動くのに false になります。ツールごとに使えるかどうかは、`doctor --json` の `tools` を見てください。

あとはエージェントに話しかけます。

> 「`interview.mp4` の 0:45–1:20 と 5:00–5:25 を残して、60 秒のリールにして」

エージェントは `cut.py --segments 0:45-1:20,5:00-5:25 --accurate` で切り出し、できたファイルに `render.py --template reels` をかけ（9:16 のクロップ、音量、書き出し、`check.py --platform reels` までを 1 つのコマンドで行います）、`look.py` で画面を見ます。そのあと、見たコンタクトシートを添えて「final.mp4: 60.00 秒、1080×1920、30 fps、AAC ステレオ」と報告します。

<a id="deliver-to-a-platform"></a>

### プラットフォーム向けに書き出す

配信先ごとに 1 つのコマンドで書き出せます。アプリの UI に隠れる部分も避けます。

```bash
S=~/.claude/skills/ffmpeg-skill/scripts    # インストーラーがツールを置く場所
python3 $S/render.py talk.mp4 --template tiktok --cues cues.txt
```

このコマンドは、同梱の `templates/tiktok.json` に値を入れて実行します。9:16 にクロップし、字幕を 1 語ずつ、TikTok の説明欄より *上* で、いいねの列にかからない位置に出します。音量は −14 LUFS にそろえ、`tiktok` のプリセットで書き出し、できたファイルを `check.py --platform tiktok` で確かめます。字幕の大きさは納品の表から決まり、長い文は 2 つの字幕に分けずに、収まるまで文字を小さくします（値を入れたプロジェクトの `"fit_size": "on"`）。テンプレートに独自の `fit_size` があるときや、`--brand` で字幕の大きさを決めているときは、そちらを使います。テンプレートは `tiktok`、`reels`、`shorts`、`youtube-shorts`、`youtube`、`x`、`linkedin`、`facebook`、`podcast`、`audiogram` の 10 種類です。`--template all`（またはカンマ区切りのリスト）は、同じ編集から 7 つの配信先（`tiktok`、`reels`、`shorts`、`youtube`、`x`、`linkedin`、`facebook`）向けの動画を書き出し、結果の表を `<name>_pack.md` に書きます。`-o` を付けなければ、ファイルは入力と同じ場所にできます。`--dry-run` は、書き出さずに、動かす予定のコマンドをすべて表示します。`render.py --list-templates` は、各テンプレートのフレーム、上限、セーフゾーンを表示します。プラットフォーム名には別名も使えます（`youtube-shorts` = `shorts`、`ig` = `reels`、`twitter` = `x`、`fb` = `facebook`）。

ツールは単独でも、どのシェルからでも使えます。

```bash
python3 $S/probe.py input.mp4 --compact
python3 $S/fit.py input.mp4 --duration 60 --method trim --aspect 9:16 --dry-run    # 尺の切り詰めと縦型化を計画する
python3 $S/export.py input.mp4 --preset reels --json                 # 出力を調べた結果つきの構造化された結果
```

Windows の Git Bash では、Python を Microsoft Store から入れた場合にだけ `python3` が PATH にあります。python.org から入れた場合は `python`（または `py` ランチャー）です。「command not found」と出たら、上の `python3` を `python` に置き換えてください。`bin/install.js` と `doctor`/`contract` は自動で判断するので、置き換えが要るのは上のスクリプトの例だけです。

ほかの頼み方と、そのとき動くコマンド: [examples/README.md](examples/README.md)。生成した映像ですべてを通しで動かすには `npm run demo`（[docs/demos.md](docs/demos.md) のギャラリー）。頼み方から確認までを 1 件ずつ追った例: [docs/use-cases/](docs/use-cases/README.md)（英語）。

<a id="how-it-works"></a>

## しくみ

エージェントは `SKILL.md` を読み、FFmpeg のツールを決まった引数で実行して、JSON の結果を確認します。MCP からも同じツールを使います。間に入るサーバーは独自のツール表を持たず、契約からツールの一覧を作ります。[実行と MCP の構成図](references/architecture.ja.md)を参照してください。

<a id="design-principles"></a>

## 設計の原則

スキルのファイルでエージェントに伝え、コードで守っている決まりです。

1. **編集の前に測る。** ファイル名から判断するツールはありません。どのツールも、まず入力の長さ、fps（可変フレームレートの検出つき）、解像度、回転、ビット深度、Dolby Vision を含む HDR の形式、色のタグ、すべての音声ストリームを読みます。計画のために同じ数値を見たいときは `probe.py` を使います。
2. **できるだけ劣化なしで。** `cut.py` と `loudness.py` は、触る必要のないものをストリームコピーします（`join.py` はクロスフェードと、合わないクリップをそろえるために再エンコードします。`--copy --transition none` は、すでに合っているクリップをストリームコピーでつなぎます）。再エンコードするのは、フレーム単位で正確に切る、フィルターをかける、形式を変える、キーフレームが許容範囲より遠い、のどれかのときだけです。
3. **書き出す前に計画する。** どのツールも `--dry-run`（ffmpeg のコマンドを表示し、何も書かない。`verify` は無視します）、`--plan FILE`（ドライランを、入力のフィンガープリントつきの計画として保存し、あとで `render.py FILE` が実行する。入力が変わっていればエラーにします。`render` と `verify` では使えません）、`--json`（出力を調べた結果つきの構造化された結果）、`--fast`（プレビュー品質）、`--progress`（進み具合と残り時間）、`--timeout`（止まった ffmpeg を終了させて報告し、いつまでも待たない。Ctrl-C や SIGTERM も同じく実行中の ffmpeg を止め、途中までの出力を消し、`kind: interrupted` を報告します）、`--overwrite`（既存の出力を置き換えてよいという指定）を受け取ります。これはテストで確かめています。契約でドライラン中に ffmpeg を動かさないとしているツール（`ffmpeg_execution: none` と、測定のフラグを付けない `cut` と `metadata`）は、ffmpeg を偽物に差し替えて `--dry-run` で動かし、ffmpeg が呼ばれず、ファイルもできないことを確かめます。`--dry-run` に対応するすべてのツール（`verify` 以外）は、デコードのたびに記録する ffmpeg で動かし、ファイルができないことと、デコードしたツールが契約で `analysis_only` としたものだけであることを確かめます。
4. **機械が読める契約。** `contract --json` は 41 個のツールすべて（と、`fit --rect` の別名で `alias_of` の印が付いた `crop`）について、次のことを出力します。パーサーから作った入力スキーマ、出力スキーマ、役割、常に必要な FFmpeg の機能と条件つきで必要な機能、ドライランへの対応、あとで実行する検証のツール、目での確認が必要か、`mutates_input: false`。`provides` には、同じツールを、リポジトリをまたいで使う Capability の id（`ffmpeg-skill.cut`、`ffmpeg-skill.loudness` など）で並べます。[`kajisho5/AI-video-production-OS`](https://github.com/kajisho5/AI-video-production-OS) の `CapabilityContract.provides` で使うためのものです。詳しくは `docs/contract.md` にあります。
5. **契約から作る MCP。** `mcp/server.py` は `tools/list` を契約から作ります。ツールの名前、順番、`inputSchema` がスクリプトとずれることはなく、テストが両者をバイト単位で同じに保ちます。
6. **機能の検出。** `doctor` は `ffmpeg -encoders / -decoders / -filters / -bsfs` を読み、ツールが必要とする部品（libx264、libass、zscale、loudnorm、xfade など）のどれがこのビルドにあるかを、作業が ffmpeg の中で失敗する前に報告します。
7. **わからないことは、無いことではない。** 一覧が読めないとき（パーサーの知らない並び、ffmpeg が 0 以外で終わった）、影響を受ける機能は `unknown` になります。`missing` とも `available` とも扱いません。入っているフィルターを無いと報告したり、検出の失敗を合格にしたりはしません。
8. **結果を確かめる。** 出力を調べ、映像が変わったとき（字幕、重ね合わせ、クロップ、色、トランジション）はエージェントが `look.py` を実行して PNG を見ます。報告は、`Look:` の行にその画像の名前を書いて、はじめて終わります。音声だけの作業は `Look: not needed` と書きます。**画像を見るのは呼び出したエージェント自身で、このスキルにその機能はありません。** `look.py` は PNG を作るだけです。顔、商品、被写体、フレームやシーンの「面白いところ」を見つける機能は、このリポジトリのどこにもありません。クロップや縦型化でフレームの特定の部分を残す必要があるとき（`fit.py --fit crop --crop-x/-y`、[ツール](#tools) を参照）、その PNG を見て位置を選ぶのはマルチモーダルなエージェントです。画像を見ない呼び出し側（スクリプトや、シートを見ない CLI の利用者）は、位置を自分で決めて渡します。渡さなければ、単純に中央をクロップします。`scenes.py --highlights` も、測れる目安（`--rank-by audio` か `--rank-by duration`）でシーンの候補を並べるだけで、内容では並べません。シートを見て選ぶのはエージェントです。
9. **報告のラベルは 1 つ。** 終わった作業は `Done:`、失敗やエラーで止まったものは `Failed:`、一部だけの結果は `Done:` で、足りない部分を `Notes:` に書きます。`Done (partially):` のような 3 つ目のラベルは使いません。
10. **元のファイルを残す。** 入力を上書きするツールはありません。出力は、指定が無ければ `<input>_<operation>.<ext>` という名前の新しいファイルで、テストが実行後にすべての入力のハッシュを取ります。

<a id="tools"></a>

## ツール

公開ツールは 41 個で、すべて Python 3.10 以上の標準ライブラリだけで書かれ、どれも `--help`、`--dry-run`、`--json`、`--plan FILE`（ドライランを計画として書き出し、あとで `render.py` で実行する）に対応し、失敗すると 0 以外で終わって stderr に理由を書きます。`--json-brief` は、同じ結果を、呼び出し側が使う部分だけに絞って出します。中身は status、output、`verified`、出力を調べた結果の短い `summary`、ツール固有のキーで、コマンドは行の代わりに数だけを出します。バイト数はおよそ 3 分の 1 です。`export.py`、`render.py`、`batch.py`（プリセットかプロジェクトが決める）以外の再エンコードするツールはすべて `--codec h264|hevc|av1|prores` と `--quality N` を受け取り、`export.py` と同じく `--hw`/`--no-hw`（Apple Silicon の Apple VideoToolbox、明示したときだけ。下の `doctor` を参照）も受け取ります。`audio.py --music-start` / `--effects-start` 以外の時間フラグは、秒、`mm:ss`、`hh:mm:ss.fff`、SMPTE の `hh:mm:ss:ff` を受け付け、`@fps` を付けられます。この 2 つのフラグは数値の秒だけを受け付けます。

**Analysis and inspection**（分析と確認）

| ツール | すること |
|---|---|
| `probe.py` | 長さ、fps（+ VFR の検出）、解像度、コーデック、ビット深度、Dolby Vision を含む HDR の形式（`hdr` は本物の PQ/HLG/DV の伝達特性のときだけ、`bt2020_or_hdr` は BT.2020 の SDR でも）、色空間、回転、すべての音声ストリーム。`--analyze` は Log の映像を見分けます |
| `scenes.py` | シーンの切れ目、音のピーク、見どころの候補（`--rank-by audio` は大きい順、`--rank-by duration` は長い順。どちらも目安で、「いちばん良い」という意味ではありません）とシーンごとのシート。`cut.py --segments` 用のカットリスト。`--beats` は音楽のビート（テンポ、ビートの時刻、確からしさ）を測り、`--shots` は測ったオプティカルフローで各ショットを static/pan/motion に分け、`--audio-peaks` は秒ごとの dBFS を並べ、`--speech` は話し声と音楽の比を報告します（分類ではありません）。`--find "TEXT" --words words.json` は、その単語や言い回しが話された時刻と、`cut.py --word-segments` に渡す単語の番号を出します |
| `look.py` | コンタクトシート、1 枚のフレーム、並べての比較を PNG で書き出し、エージェントが作ったものを見られるようにします。`--safe NAME` はプラットフォームの UI が隠す部分に色を付け、`--guides title,action,4:3` は放送のセーフエリアを描きます（PNG の上だけ） |

**Editing**（編集）

| ツール | すること |
|---|---|
| `cut.py` | イン/アウトや複数区間のカット。まず劣化なしの `-c copy`、だめなら再エンコード。`--accurate` で映像はフレーム単位、音声はサンプル単位で正確に切ります。`--smart` は H.264 をフレーム単位で正確に切り、カット点の途中の GOP だけを再エンコードし（素材に合わせ、そのパケットとフレームで確かめます）残りはコピーします。SDR の HEVC の素材は HEVC で再エンコードし（x264 にするなら `--no-keep-hevc`）、`.mp4`/`.mov` 1 本のコピーはエディットリストを残すので、キーフレームがあとにずれない限り映像は `--start` から始まります（ずれたときは `start_snapped` に出ます。`--no-edit-list` ならキーフレームから始まります）。`snapped_segments` はコピーがどこから始まりうるかを、切り出したキーフレームと照らして示します（`copy_drift_large` は `--accurate` を勧めます）。VFR の確かめ方は `--vfr-guard` で選びます（既定は `sampled`）。`precision` を報告します。`--snap beats` はイン/アウト点を測ったビートに動かし、測れるビートが無ければエラーにします。`--remove A-B,...` は指定した区間を取り除き、残りをつなぎます |
| `join.py` | クリップを端と端でつなぎ（既定。`--transition fade` などの xfade トランジションならクロスフェードします）、サイズ、fps、サンプルレート、チャンネルのレイアウトをそろえます（いちばん広いクリップのもの、または `--channels`）。音声だけの入力は音声としてつなぎます。`--list parts.txt` は生成した部品（TTS の行など）を読み、まずすべてを確かめます。見つからない、空、読めない部品があれば、1 回のエラーでその名前をすべて示します（`--on-missing skip` なら飛ばして報告します）。`--copy --transition none` はストリームが合うクリップをストリームコピーでつなぎ、結果を測ります。ストリームが合わなければ、合わないクリップの名前を示してエラーにします。`--transition none --audio-lead S` / `--audio-lag S` は J カット / L カットを作ります（次の音が映像より S 秒早く始まる / 最後の音が映像の切り替わりのあと S 秒続く。同期は保たれます） |
| `silence.py` | 無音（デッドエア）を見つけて取り除きます（ジャンプカット）。話し声の前後に余白を残し（`--margin`、前後に 0.2 秒）、カットリストを表示・書き出すか、素材から出力への時刻の対応を書きます（`--timemap`、JSON か CSV）。すべてのカット点のレベルを報告し、息や語尾にかかりそうなところに警告を出します。`--filler` はフィラー（言いよどみ）も取り除きますが、音声認識エンジンが時刻を付けたところだけです。`--speech-aware` は文の中の息つぎを残し、文の切れ目の無音だけを切ります。`--filler` とは同じ `keep_ranges()` で組み合わさります。`--margin-lead` / `--margin-tail` は話し声の前と後に残す量を変え、単語の時刻があれば `--sentence-min-silence` / `--sentence-margin-tail` で、文の終わり（文字起こしの句読点）のあとの無音だけ、最短の長さと余白を別に決められます |
| `fit.py` | 尺（大きな速度変化には方法を選ぶ）、縦横比（パッド、クロップ、ぼかしの塗り）、正確なサイズに合わせます。`--rect W:H:X:Y` は正確なピクセルの箱を拡大縮小なしで切ります（`W:H` だけなら中央。`crop.py --x --y --width --height` は同じコードを動かす別名です）。`picture` は書き出したフレームを測ります。`crop_check` は捨てた部分の動きや細部に印を付け、`--crop-x`/`--crop-y` を提案できます。`--crop-path FILE` は、渡した軌跡（detection-skill の `reframe@1` の文書か、時刻つきの x/y の点のリスト）に沿って、クロップの窓を時間とともに動かします。90/180/270 度の回転、上下左右の反転、固定 fps への変換も。 |
| `cropdetect.py` | すでにある黒い帯（レターボックス/ピラーボックス）を測り、それを取り除く `fit.py --rect` 用の矩形を報告します。分析だけで、ファイルは書きません。`--motion-centre` は代わりに秒ごとの動きの中心を報告します。9:16 に切り抜くときの参考用で、報告だけです。クロップを選ぶのは呼び出したエージェントで、自動では切り抜きません |
| `deinterlace.py` | インターレースの素材をデインターレースします（`yadif`）。`--mode frame`/`field`、`--parity` |
| `denoise.py` | 映像のノイズや粒子を減らします（`hqdn3d`）。`--strength low/medium/high` か、空間/時間方向の値を個別に |
| `redact.py` | 正確なピクセルの矩形を、クリップ全体にわたってぼかす、モザイクにする、または（`--mode delogo`）周りから補間して消します。矩形は呼び出し側が指定します。顔、ナンバープレート、ロゴを見つける機能はありません。`delogo` は周りの画素で埋めるだけで、インペインティングではありません |
| `sphere.py` | 360 度/全天球の映像から、ふつうのカメラで撮ったような平面の映像を切り出します（`--yaw --pitch --roll --h-fov --v-fov`）。被写体の追跡はなく、与えた向きだけです |
| `straighten.py` | 水平線の補正のために任意の角度で回転します（`--degrees`、`--fit crop/pad`）。`fit.py --rotate` のちょうど 90 度の回転とは別のものです |
| `insert.py` | 静止画を、音の無い、決まった長さの動画クリップ（タイトルカード、エンドスレート）にします。正確なフレームサイズ / fps で、Ken Burns のズーム/パンも付けられます |
| `background.py` | 単色または 2 色のグラデーションのクリップを、正確なサイズと長さで作ります。入力ファイルはいりません。`--transparent` は、グラフィックスを描くための完全に透明なキャンバスを書きます（ProRes 4444、QuickTime Animation、PNG、アルファつきの VP9） |
| `reverse.py` | 逆再生（映像と、`--no-audio` でなければ音声も） |
| `stabilize.py` | 2 パスの手ぶれ補正（`vidstabdetect`/`vidstabtransform`） |
| `sequence.py` | 連番（`frame_%04d.png`）またはグロブに合う静止画を動画にします |
| `waveform.py` | 音声トラックを波形やスペクトルの動画にします。カット時刻の波形の PNG には `--at` を、`--platform`、`--title`、焼き込み字幕つきの動画のオーディオグラムには `--image` を使います |
| `freeze.py` | 1 つのフレームを N 秒止めます（`--at`、`--hold`、`--mode insert/extend`）。エンドカードの静止や、笑いの間に |
| `pad.py` | タイムラインの最初や最後に黒/無音の余白を足します（`--start`、`--end`）。フレームごとに帯を付ける `fit.py --fit pad` とは別のものです |
| `speedramp.py` | `--segment START-END:FACTOR`（繰り返し可）で、クリップのタイムラインに沿っていくつかの一定速度を段階的に切り替えます。1 つの区間なら `--speed F --start A --end B` でも指定できます。クリップ全体を 1 つの速度にする `fit.py` とは別のものです |
| `loop.py` | クリップを `--times` N 回、または目標の `--duration` まで繰り返します。背景のループや、決まった枠の長さを埋めるのに。`--crossfade` はつなぎ目をなめらかにし、`--boomerang` は順再生のあと逆再生します |
| `broll.py` | ある時間だけ A ロールの上に B ロールのクリップを挟み（`--insert B --at T --duration D`、繰り返し可）、また戻ります。既定では A の長さと音声は変わりません |
| `metadata.py` | `TIME TITLE` のテキストファイルからコンテナのチャプターマーカーを、title/artist/comment のタグとともに書きます。すべてのストリームはビット単位でそのままコピーします。`--auto-chapters` は測った無音とシーンの切れ目からマーカーを提案し、あとで名前を付け直す前提で `Chapter N` と名付けます |
| `grid.py` | `--cols`x`--rows` 個のクリップを 1 つのグリッドに合成します。既定では各セルをレターボックスにし、ファイル名のラベルを付けます（付けないなら `--label none`） |

**Audio**（音声）

| ツール | すること |
|---|---|
| `audio.py` | 3 段階の強さの声のクリーンアップ（`--voice light\|medium\|strong`）、FFT のノイズ除去、数値で指定するコンプレッサー / リミッター / ゲート、サイドチェインのダッキングつきの BGM（`--duck-amount/-threshold/-attack/-release`）、BGM や効果音を入れる位置を秒で決める `--music-start` / `--effects-start`（0 以外の開始位置は、ミックスのレートがわかっていればサンプル単位で合わせます）、ダッキングしない効果音（`--effects`）、`--stereo-widen`、決まった法則でのパン（`--pan P`、`--pan-law`、`--music-pan`、`--effects-pan`）、フェード、5.1 → ステレオ、トラックの差し替え、取り出し（`-o out.wav`）、`--audio-stream N`、音程を変えないテンポの変更（`--tempo`、0.5–2.0 の atempo の段）、サンプル数で正確な長さ（`--length-samples`）、リサンプリング（`--sample-rate`）、番号で選ぶ 1 チャンネル（`--channel N`）。どれも出力から読み戻して確かめます。`--track FILE`（繰り返し可）と `--track-name` / `--track-lang` は、入力の音と各ファイルの音を、名前と言語のタグつきの別々の音声トラックとして `.mov`、`.mkv`、`.mp4` に書きます。それぞれそのままで、出力から読み戻して確かめます |
| `sync.py` | 2 つの収録のずれを音声の相互相関で求め（1 ms、純粋な Python）、クロックのズレを補正し、そろえた映像か音声を出します（音声どうしだけ。口の動きや顔の検出はしません）。3 台目以降のカメラは追加の `more_sources` の位置引数です（`sync.py REF A B ...`）。`second` という引数の名前はそのままです |
| `loudness.py` | 2 パスの EBU R128 `loudnorm` で −14 LUFS / −1 dBTP か任意の目標に（範囲は `--lra`）。映像はストリームコピーします。書き出したファイルをもう一度測り、`--tp` を満たすまで再エンコードします（非可逆のエンコーダーは超えることがあるため）。`--measure-only`。`--versions streaming,ebu-r128,broadcast-jp`（または `LUFS/TP` の組）は、1 本のマスターから目標ごとに 1 ファイルを書き、それぞれ書いたあとに測って `versions` に並べます（`output` は null）。`verified` は、すべての版がそれぞれの目標を満たしたときだけです |

**Picture**（映像）

| ツール | すること |
|---|---|
| `caption.py` | フォント、サイズ、色、縁取り、位置を指定して SRT/ASS を焼き込みます。時刻つきのプレーンテキストから SRT を作ります。セーフエリアに収まるように折り返します。`--platform` を付けると、その配信先の左右のセーフゾーンに合わせます。言葉の切れ目を選ぶ改行（`--wrap phrase\|measured`）と `--max-lines`/`--min-duration`/`--offset`。`--mode mux` は `--srt file:lang` を繰り返し受け取り、言語のタグつきで切り替えられる複数のトラックを 1 ファイルに入れます。ラテン文字以外は文字体系でフォントを選びます（`--lang`）。話し声の大きさか実際の単語の時刻に合わせた、アニメーションと 1 語ずつのカラオケ。`--fit-size` は、文を分ける代わりに、字幕が `--max-lines` に収まるまでサイズを小さくします（サイズをプラットフォームの表から決める納品テンプレートでは、既定で有効です）。渡された字幕をそのまま焼き込んだときは `caption text unchanged` と表示します。手元での文字起こしもできます（任意） |
| `overlay.py` | ロゴ、ウォーターマーク、タイトルを、位置、時間の範囲、不透明度、フェードを指定して重ねます。`--platform NAME` は、その配信先の UI にかからない位置に置きます。`--video` はピクチャーインピクチャー、`--chromakey` はグリーンバックの合成、`--place` はレイヤーの範囲を選んだ時刻に置きます。`--keep-alpha` は透明なキャンバスやアルファつきのクリップに合成し、結果をアルファつきで書きます。アルファつきの VP9 のレイヤーは透明さを保ちます |
| `graphics.py` | ブランドキットから FFmpeg が描く、ロワーサード、タイトルカード、チャプターのチップ、プログレスバー、カウントダウン、画面隅のロゴ（コーナーバグ）、SNS のステッカー、冒頭のフックカード、ミームのキャプション。`--platform NAME` は、その配信先のセーフゾーンの内側に収めます。`--text-render` は字形の整形が必要な文字を libass に通し、`--emoji-assets` はカラーの絵文字を合成します。`--keep-alpha` はテンプレートを透明なキャンバスに描き、要素ごとのアルファのレイヤーにします |
| `color.py` | HDR10 / HLG / Dolby Vision → SDR BT.709 のトーンマッピング、DV のレイヤーの除去、3D LUT（.cube）、色のタグの書き換え、数値で指定する一次補正（露出/コントラスト/彩度/ガンマ/ホワイトバランス/リフト・ゲイン/レベル/カーブ）。`--keep-alpha` はアルファつきのクリップをグレーディングしてアルファを残し、フレームごとに確かめます。`--legalize bt709\|ebu-r103`: 4:2:0 への変換のあとで放送の規定範囲（リーガルレンジ）に収め、書き出したファイルで測ります |

**Delivery**（納品）

| ツール | すること |
|---|---|
| `export.py` | プリセット `youtube`、`youtube4k`、`reels`、`tiktok`、`shorts`、`linkedin`、`facebook`、`x`、`youtube-hdr`（HEVC Main10、素材の HDR のタグを残す）、`youtube-av1`、`prores`、`dnxhr-lb`/`sq`/`hq`/`hqx`/`444`、アルファつきのマスター `prores4444`/`prores4444xq`/`qtrle`/`vp9-alpha`/`hap-alpha`、`png-sequence`（番号付きの RGBA の PNG とマニフェストを新しいフォルダーに）（アルファを読み戻す）、`key-fill`（スイッチャー用のフィルとキーの組）、`h265`、`gif`（`--gif-fps`、`--gif-dither`、`--gif-colors`）、`copy`。HDR のものと編集用のマスター（`prores`、`dnxhr-*`: 素材のタグを残し、コーデック、プロファイル、ピクセル形式を読み戻す）以外はすべて BT.709 のタグを付けます（BT.601 の行列や RGB の素材は、ラベルの付け替えではなく BT.709 に変換します）。`--normalize` は同じ呼び出しの中でプラットフォームのラウドネスを満たします（`render.py` はプラットフォームのプリセットで既定で有効にします）。`--max-mb MB` は 2 パスのエンコードでファイルをサイズの上限に収め、測ります。`--preset copy --repair` は壊れたファイルを入れ直し（タイムスタンプを作り直し、壊れたパケットを落とす）、前後のエラーの数を数えます |
| `proxy.py` | AI による分析、プレビュー、編集の判断に使う、小さく低ビットレートのプロキシ。`--width`/`--scale` で縮小、プロキシ品質の `--quality`（既定 30）、`--fps`、`--no-audio`。納品用のプリセットではありません |
| `check.py` | YouTube、Shorts、Reels、TikTok、X、LinkedIn、Facebook、放送、ポッドキャストの仕様に対して PASS / WARN / FAIL を出します。書き出しのプリセットやテンプレートと同じ納品の表を使います（ポッドキャストはチャプターマーカーとチャンネル数も報告します）。失敗ごとに直し方を示し、行ごとに `format` / `judgement` の種類を付けます。表のアップロード上限を超える長さやファイルサイズは `basis: guidance` の印つきの WARN です（プラットフォームは上限を変えるので、最新の値はアップロードする人が確かめます）。`--max-duration` / `--max-mb` は呼び出し側自身の上限で、`--platform` を指定したときは FAIL にします（指定しなければ、長さの超過はほかの判断の行と同じく WARN）。`--content` は、黒いフレーム、止まったフレーム、無音、短い音切れ、1 フレームだけの閃光、単色だけの先頭フレームの行を足します。`--compare REF` は基準との SSIM/PSNR を測り、`--expect-changed SPAN\|none` を付けると、変えてよいと指定した区間の外で映像が変わっていたら失敗にします。`--levels bt709\|ebu-r103` は、放送の規定範囲（リーガルレンジ）を外れた輝度と色差のサンプルを、クリップごと、区間ごとに数え、Y/U/V の最小/最大を出します。`--expect-identity` は、そのファイルが、ツールが書いたと報告したもの（`output_identity`）と同じかを確かめます |
| `report.py` | 1 ファイルの HTML の納品レポート。前後のシート、メディアの事実、ラウドネス、適合性、実行したコマンド。`--pack` は SNS パックの表を描きます |

**Orchestration**（まとめて動かす）

| ツール | すること |
|---|---|
| `render.py` | 宣言的な `project.json`（クリップ、トランジション、字幕、SNS のステッカー/フック/ミームのグラフィックスや、最終のフレームに合わせたピクチャーインピクチャーやクロマキーの `video` レイヤーを含む重ね合わせ、音楽とステムのレベル、ラウドネス、書き出し、チャプターマーカー、検査）から編集全体を書き出します。`--init`、`--dry-run`、`--stop-after`、`--cache DIR`/`--from STAGE`（変わっていない段を使い回す）。字幕のブロックでは、文字の大きさの調整方法（`fit_size`、`min_size`、`fit_size_scope`）を決められ、字幕の段の結果は `caption` に出ます。`--template NAME INPUT` は同梱の納品テンプレートを書き出します（`--template all` は SNS パック全体とその表を書きます）。`--export-timeline edit.fcpxml\|.xml\|.edl\|.otio` は書き出す代わりに、カットを Final Cut、DaVinci Resolve、Premiere 用の編集タイムラインとして書きます（`.xml` は Premiere がそのまま読み込める Final Cut Pro 7 XML / XMEML）。クリップ、速度、ディゾルブ、リンクされたクリップ音声、音楽のベッド、チャプターマーカーが引き継がれます。`.xml` では、映像ディゾルブの片側だけに音声がある場合、その音声はクロスフェードされずカットされ、タイムラインの `notes` がそれを報告します。また `.xml` は `overlays[]` の `image`・`logo`・`video` 項目をそれぞれの映像トラック上にタイミング・`position`・`scale`・`opacity` つきで書き出します。書き出せなかったものは `not_exported` に並びます。`--compare-project OLD.json` は、2 つのプロジェクトの違い（字幕、レイヤー、両端のトリム、ファイル全体の設定）から変わってよい範囲を求め、前回の書き出しと比べて、ほかの部分が変わっていないかを確かめます。範囲を決められない変更はエラーにします。プラットフォーム向けの書き出しで、切っていないクリップが 1 本なら（`audiogram` 以外の動画の `--template` がそうです）、字幕、タイトル、ロゴも含めて 1 回だけエンコードします。`render_path` は `fused` か `staged` で、理由は `render_path_reason` に出ます（`--staged` なら段ごとに 1 ファイルを書きます） |
| `batch.py` | 手順のレシピかプロジェクトを、内容のハッシュによるキャッシュつきでフォルダに適用します。`--watch`。`--jobs N` は共通の `--timeout` 1 つの下で複数のファイルを同時に処理します。ファイルを書く手順には、`{out}` か `-o`/`--output` で出力先を書いておきます。出力先を書かず、既定の場所に書き出す手順はエラーになります（`step_writes_without_out`） |
| `multicam.py` | 何台のカメラや録音機でも音声でそろえ（ズレ補正つき）、切り替えのリストに沿ってカメラを切り替えます。`--switch energy` は手で作ったリストの代わりに、その瞬間いちばん音の大きいカメラに自動で切り替えます（音の大きさで話し手を推測するもので、話者の識別ではありません。話す人それぞれの声が、別々のカメラのマイクに入っている必要があります）。`--min-shot`（ショットの最短の長さ）と `--edl`（CMX の EDL ではなく単純な START-END のカットリストを書きます。Premiere/Resolve 用には `--write-project` のあと `render.py --export-timeline`） |
| `verify.py` | 実機のファイルでツール一式を動かし、手順ごとに PASS / FAIL を報告します |

ツールではありませんが、外から使うもの: `mcp/server.py`（MCP の通信路）と `scripts/_contract.py`（`contract --json`、`doctor`）。全ツールのフラグごとの説明: [references/scripts.md](references/scripts.md)。

<a id="audio-is-a-first-class-input"></a>

## 音声だけのファイルも同じように扱えます

WAV、FLAC、MP3、M4A/AAC、OGG、Opus、Matroska の音声（MKA）は、動画と同じコマンドのまま、`probe`、`cut`、`join`、`silence`、`loudness`、`audio`、`sync`、`check --platform podcast` で扱えます。エンコードするとき、`.wav` は PCM、`.aif`/`.aiff` と `.caf` は 16 ビットの PCM、`.flac` と `.mka` は FLAC、`.mp3` は MP3、`.m4a` は AAC を書きます。`.mka` へのカットでは、ストリームコピーは元の音声コーデックを残し、`--accurate` は FLAC を書きます。映像つきの Matroska のカットには `.mkv` を使います。`.wma` は `cut.py` と `metadata.py` で WMA の音声のストリームコピーに対応しています。

- **取り出し。** 動画の入力に音声の拡張子を付けると映像を落とします。`audio.py talk.mp4 -o talk.wav`、またはついでにきれいにするなら `--voice -o talk.m4a`（映像より遅れて始まる音はその位置を保ち、前の部分は無音として書きます）。映像をエンコードするツール（と、映像のある素材に対する `metadata.py`）は、出力に音声の拡張子を指定するとエラーになります（`output_extension_audio_only`）。トラックは `--audio-stream N` で選びます。番号は `probe` の `audio_streams` でわかります。
- **結合。** `join.py intro.wav episode.m4a outro.wav -o full.flac` はすべてのクリップを 1 つのレートとチャンネルのレイアウトにリサンプリングし、端と端でつなぎます（`--transition fade` ならクロスフェードします）。音声と動画の入力を 1 回の結合に混ぜることはできません。
- **サンプル単位で正確な切り出し。** `cut.py talk.wav --start 1.2345 --end 2.3456 --accurate` はサンプル単位で切り、JSON は `precision`（ストリームコピーは `packet`、PCM / FLAC は `sample`、非可逆のエンコーダーが音声をフレームに切り直すときは `codec_frame`、映像は `frame`）と、測った `duration_error_ms` を報告します。`.wav` に圧縮されたパケットが入ることはありません。
- **数値で指定するダイナミクス処理。** `audio.py --compress --comp-threshold -20 --comp-ratio 4`、`--limit --limit-ceiling -1`、`--gate --gate-threshold -45`。どのフラグも、FFmpeg の `acompressor`、`alimiter`、`agate` の公開されたオプション 1 つに対応し、ffmpeg を動かす前に範囲を確かめます。呼び出し側からフィルターの文字列は受け取りません。`--limit --limit-mode true-peak` は、上限を dBTP で守り（4 倍のサンプルレートでリミッターをかけます）、書き出したファイルのトゥルーピークを測ります。
- **BGM や効果音を入れる位置。** `audio.py talk.wav --music bed.wav --music-start 1.25 -o mix.wav` は、BGM を 1.25 秒から始めます。効果音は `--effects-start` で同じように指定します。どちらも数値の秒だけを受け付けます。0 以外の開始位置は、ミックスのレートがわかった時点で 1 回だけ丸めます（レートがわからないドライランでは、整数ミリ秒の遅れとして計画します）。開始位置が、本編の音の終わり、出力の終わり、BGM を切りそろえる入力の長さのうち、わかっている中でいちばん早いものより後ろなら、エラーになります。どれもわからないときは確かめません。映像をコピーするとき、遅れて始まる映像つきの MPEG-TS/PS を `--replace` に渡すと、0 以外の開始位置は使えません。先に音を取り出してください。
- **音量の自動変化（ゲインエンベロープ）。** `audio.py talk.wav --gain-point 12.0=0 --gain-point 12.2=-6 --gain-point 15.5=-6 --gain-point 15.7=0 -o rode.wav`（または `--gain-envelope env.json`）は、時刻と dB の点のリストに沿って音量を変えます。点の間は dB で直線につなぎ（ほかのつなぎ方は `--gain-interpolation linear_amplitude` か `step`）、両端の外では端の値を保ちます。サンプル単位でかけるので、1024 サンプルのフレームではなく、指定したサンプルで変わります。`--gain-envelope-target music` か `effects` は、ミックスの前に BGM や効果音の音量を変えます。開始位置の無い BGM や効果音では、点は出力の長さの中に置きます。開始位置があるとき、`t` は音が始まるところから数えた時刻で、点を置けるのは実際に聞こえる範囲までです（BGM をループしなければ 1 回分。出力の終わりは超えられません）。ゲインは -96..24 dB、時刻は小さい順で、対象の長さの中に置きます。外れていれば、ffmpeg を動かす前にエラーになります。結果の `gain_envelope` のステップで、書き出した音量を区間ごとに測り、エンベロープと比べます。
- **数値で指定する EQ。** `audio.py mix.wav --eq peak:1000:+3:q=1.0 --eq lowshelf:120:-2 --eq highpass:40 -o eq.wav`。帯域ごとの曲線なら `--eq-file curve.json --eq-max-gain 6` で、オクターブか 1/3 オクターブの中心周波数ごとに指定します。ピーク、シェルフ、パスの各バンドを、周波数、ゲイン（-24..+24 dB）、Q で決め、ffmpeg を動かす前に範囲を確かめます（`--eq-max-gain` は値を丸めず、超えたバンドをエラーにします）。遅れは出ません。結果には、かけたバンドが並びます。持ち上げた音が書き出したファイルでクリップすると、`eq_peak` のステップが失敗になります。
- **ラウドネス。** ポッドキャストのレベルには `loudness.py talk.wav -I -16 --tp -1.5 -o talk.m4a`。`check.py talk.m4a --platform podcast` は LUFS とトゥルーピークを測り、チャプターマーカーとチャンネル数を報告します。

映像のツール（`fit`、`caption`、`overlay`、`graphics`、`color`、`export`、`look`）に音声ファイルを渡すと、映像を勝手に作らずに「input has no video stream」というエラーになります。`scenes.py` は音声ファイルも測れます（`audio_only: true`、シーンは 1 つ）。`--beats`、`--audio-peaks`、`--speech`、`--highlights` は使えますが、`--sheet` / `--shots` はエラーになります。

<a id="built-for-agents"></a>

## エージェントのために作られている

<a id="what-is-spec"></a>

### SPEC とは

**SPEC**（Self-Producing Execution Contract）は、このプロジェクトの作者
[kajisho5](https://github.com/kajisho5) が、ツールの土台にしている作り方に付けた名前です。各ツールの
`input_schema` は、契約のうち、CLI とフラグ単位で一致していなければならない部分です。これを手書きせず、スクリプト自身の `argparse` のパーサーから実行時に作ります。CLI が動くには、パーサーが正しくなければならないからです。

具体的には、`scripts/_contract.py` の `_capture_parser()` がすべてのツールのスクリプトを読み込み、`parse_args()` の呼び出しを途中で受け取って、できあがったパーサーを取り出します。フラグ、型、選択肢、既定値、必須/位置引数、同時に使えないグループがすべて入っていて、`input_schema` はそこからそのまま作ります。（`ToolSpec` のほかの項目、`role`、`capabilities`、`inputs`、`outputs`、`output_schema` は、パーサーでは表せないので、手書きの表 `TOOL_META` に書いてあります。パーサーから作るのは `input_schema` だけです。）

- **契約** にある各ツールの `input_schema` は、実行時のパーサーから直接作ります。
- **SKILL.md は 2 段構え**: エージェントが毎回読み込むファイルには、手順、依頼 → スクリプトの表、注意点ごとに 1 行を置き、長い説明は `references/gotchas.md` とほかの `references/` のファイルにあって、作業に必要なときだけ読まれます。
- **MCP サーバー**（`mcp/server.py`）は自分のスキーマを持ちません。`tools/list` は `input_schema` を含め、契約からそのまま変換されます。
- **ドキュメント**（`docs/contract.md` のフィールドの説明、この README のツールの表）には、同じ内容を書いています。`tests/test_contract.py` は CI のたびに動き、コードの実際の動きとずれていればビルドを失敗させます。テストはずれを見つけるだけで、直しはしません。

つまり、スクリプトの `argparse` のブロックにフラグを足せば、`input_schema` と MCP のツール定義は、それだけで更新されます。ドキュメントや `TOOL_META` の直し忘れは CI が見つけます。`input_schema` を別のファイルに書いていないので、更新し忘れることもありません。

<a id="machine-readable-contract"></a>

### 機械が読める契約

```bash
npx ffmpeg-skill contract --json            # または: python3 scripts/_contract.py --json
npx ffmpeg-skill contract --json --static   # 環境の検出なしで
npx ffmpeg-skill contract --json --tool cut # `tools` の下の 1 ツール分だけ（繰り返し可）: 全体（1 MB 超）の約 10 分の 1
```

契約は動くコードから作ります。別に手で保守しているものではありません。41 個のツールそれぞれ（`ffmpeg-skill/<name>`、と別名の `crop`）について、次のことを記述します。

| フィールド | 意味 |
|---|---|
| `input_schema` | ツールの argparse のパーサーから作られる: プロパティ、型、列挙、既定値、必須、位置引数の順番、同時に使えないグループ |
| `output_schema` | `--json` が出すもの: `status`、`output`、`commands`、`probe`、`output_identity`（書いたファイルの `{size, mtime_ns}`。`probe` 以外のすべてのツール）と、ツール固有のフィールド（`precision`、`checks`、`offset_seconds` など） |
| `role` | `analysis`、`analysis_and_execution`、`execution`、`verification` のどれか |
| `capabilities` | ツールが常に必要とする FFmpeg のエンコーダー、フィルター、ビットストリームフィルターと、あるフラグや入力のときだけ必要なもの |
| `supports_dry_run`, `supports_json`, `supports_json_brief` | 宣言ではなく、テストが測ったもの |
| `verification` | あとで出力に対して実行するツール（`probe`、`check`、`look`） |
| `requires_visual_verification` | 映像が変わった。コンタクトシートを見ること |
| `audio_only`, `video_required` | 音声だけの入力を受け付けるか |
| `mutates_input` | 常に `false` |
| `stability` | 名前がこの先変わるかどうか。動作の良し悪しではありません。コアの 12 個は `stable`、残りの 29 個は `beta`（[安定性](#stability)） |
| `idempotency_hint` | `bit_exact`、`content_equivalent`、`cached`、`environment_dependent` |

ツールの一覧と並んで、トップレベルに `deprecated` の一覧があります。これから消すもの、予告した時期、代わりに使うもの、どこに関わるもの（CLI、JSON、MCP、動作）かが書かれています。すでに消したものは、同じ形で `removed` にあります。

`contract_version`（2.0）はスキルのバージョンとは別の番号です。使う側は `contract_version` で形を固定し、スキルのバージョンは記録用に読みます。契約にはほかに、呼び出しの対応（構造化された引数 → argv）、成功と失敗の JSON の形（`{"status": "failed", "error": {"kind": "input | ffmpeg | output | missing_tool | timeout | verification | interrupted | internal", "message": …}}`。入力や条件が合わずに止まったときは、変わらないコードの `error.reason`（`output_exists`、`plan_inputs_changed` など）と、理由になった事実の `error.details` が付きます。警告、代わりの処理、飛ばした手順は `diagnostics` に出ます）もまとめてあります。どのツールもシェルを使わず、指定したスクリプト、`ffmpeg`、`ffprobe` のほかは実行しないことも書いてあります。フィールドごとの説明: [docs/contract.md](docs/contract.md)。

<a id="mcp"></a>

### MCP

```json
{"mcpServers": {"ffmpeg-skill": {"command": "python3", "args": ["/Users/you/.claude/skills/ffmpeg-skill/mcp/server.py"],
  "env": {"FFMPEG_SKILL_ROOTS": "/Users/you/Videos"}}}}
```

`FFMPEG_SKILL_ROOTS` は任意ですが、MCP では付けることを勧めます。付けると、指定したディレクトリ（`:` 区切り、Windows では `;`）の外にある入力や出力は、どのツールでもエラーになります（`error.reason: path_outside_roots`）。システムの一時ディレクトリは使えます。付けなければ、どのパスでも使えます。スキルが何を読み、書き、開くか: [SECURITY.md](SECURITY.md#what-you-install-and-what-it-touches)。

Windows では、Python を Microsoft Store から入れた場合にだけ `python3` が PATH にあります。python.org から入れた場合は `python`（または `py` ランチャー）です。MCP クライアントがサーバーの起動に失敗したと報告したら、上の `"command"` を `"python"`（または `where python` のフルパス）に変えてください。

`mcp/server.py` は stdio で JSON-RPC をやり取りするサーバーで、独自のツール表は持ちません。`tools/list` は起動時に契約から作り、契約と同じ順番に並べます。`inputSchema` は各ツールの `input_schema` を変換したものです。既定で並べるのはコアの 12 個（`render`、`look`、`caption`、`export`、`check`、`fit`、`cut`、`audio`、`loudness`、`graphics`、`silence`、`probe`）だけなので、めったに直接呼ばない 29 個のスキーマでコンテキストを使わずに済みます。41 個すべてを並べるには `FFMPEG_SKILL_MCP_FULL=1` を設定します（`crop` のような別名は呼べますが、並びません）。並んでいないツールも、すべて `tools/call` で呼べます。`tools/call` は、構造化された引数を argv に直して、指定されたスクリプトを実行します。`argv` をそのまま渡す形も互換のために受け付けますが、正式な形ではないと印を付けます。`python3 mcp/server.py --list` はツールの一覧を表示し、`--call probe '{"inputs": ["a.mp4"]}'` はシェルから 1 つ実行します。

どの `inputSchema` にも `json` と `progress` はありません。サーバーが自分で付ける通信用のフラグで、ツールの引数ではないからです。クライアントが送ってきてもエラーにはしません。

`tools/call` の最中にエンコードの進み具合を受け取るには、`params._meta.progressToken` に文字列か整数を送ります。サーバーはそのトークンを付けて `notifications/progress` を送り、わかるときは、いま動いている FFmpeg の進み具合と残り時間を知らせます。ツールの最終結果は別に届きます。ドライランと、トークンの無い呼び出しでは、通知なしで結果だけを返します。

構造化された引数の値が、オプションとして読まれることはありません。`-` で始まる値（重ね合わせの文字 `-50%`）は `--flag=value` として渡し、`-` で始まる位置引数は `--` のあとに置きます。`probe`、`check`、`cropdetect` は `readOnlyHint` の注釈が付き、MCP ではファイルを書きません（この 3 つに `plan` を渡すと、構造化された引数でも `argv` でもエラーになります）。ほかのツールはすべて `destructiveHint` です。`overwrite` を付ければ既存のファイルを置き換えるからです。詳しくは `docs/contract.md` の「MCP relationship」にあります。

サーバーには `prompts` の機能もあります。ツールの呼び出しを自分で組み立てる代わりに、名前で頼める 5 つの手順のレシピです: `reel`、`podcast`、`multicam`、`delivery_check`、`hdr`。`prompts/list` はそれぞれの名前、説明、引数を返します。`prompts/get {name, arguments}` はテンプレートに引数を入れ、実行するコマンドの行と、あとで確かめることを書いたテキストのメッセージを 1 つ返します。新しいツールが増えるわけではなく、書かれているコマンドはどれも `tools/call`（か CLI）で実行できるものです。

小さな編集だけなら、サーバーの `env` を
`{"FFMPEG_SKILL_MCP_TOOLS": "probe,cut,fit,export,check"}`
にします。クリップを調べる、切る、縦横比を変える、書き出す、検査するツールだけが並びます。字幕を付けるなら `caption` を足すか、`prompts/list` のレシピを使います。ツールの名前はカンマで区切ります。並ぶ順番は契約と同じです。`FFMPEG_SKILL_MCP_FULL=1` も設定すると、そちらが優先され、すべてのツールが並びます。並んでいないツールも名前で呼べます。詳しくは [契約の説明](docs/contract.md#default-toolslist-surface-core-12-opt-in-for-all-41) にあります。
プロジェクトファイルで編集するエージェントには、いちばん小さい `render,probe,look,check` で足ります。プロジェクトに書いた段は `render.py` がすべて実行します。

| `tools/list` の設定（4.40.43 の後に測定） | JSON-RPC の応答 | 1 トークン 4 バイトとしたおよそのトークン数 |
| --- | ---: | ---: |
| 既定の 12 個 | 80.2 kB | 20,000 |
| 全 41 個 | 198.0 kB | 49,500 |
| 上の 5 つのツールの編集用リスト | 26.9 kB | 6,700 |
| `render,probe,look,check` | 17.5 kB | 4,400 |

バイト数には、JSON-RPC の外枠と最後の改行も入っています。トークン数はクライアントとトークナイザーによります。

<a id="capability-detection"></a>

### 機能の検出

```bash
npx ffmpeg-skill doctor          # 人が読む形
npx ffmpeg-skill doctor --json   # available / missing / missing_optional / unknown / detection / errors / tools / gpu_encoders / ffmpeg_security / ffmpeg_tested
npx ffmpeg-skill doctor --usage  # 手元の使用記録の件数（FFMPEG_SKILL_USAGE_LOG で記録を有効にしたとき）
```

`doctor` は `ffmpeg -encoders`、`-decoders`、`-filters`、`-bsfs` を読み、契約に書いてあるすべての機能について、このマシンのビルドにあるかを調べます。結果は機能ごとに `available`、`missing`、`unknown` のどれかです。必要なものがすべてあれば 0、足りないものがあれば 1、足りないとは言えないが必要な機能の有無がわからなければ 2 で終わります。検出が有効なら（既定）、`contract --json` の `capabilities` にも同じ一覧が出ます。`doctor` はフォントも報告します。drawtext の既定のフォントファミリーと、`fonts.scripts` です。`fonts.scripts` は、文字体系ごと（ar、bn、el、gu、he、hi、ja、km、kn、ko、lo、ml、my、pa、ru、si、ta、te、th、vi、zh）の `available`/`missing`/`unknown` と、使うフォントのファイルです。「このマシンで韓国語の字幕を描けるか」が、作業の前にわかります。`doctor --json` の `tools` は、ツールごとに 1 つの答えにまとめたものです。`{"caption": {"usable": "no", "missing": ["filter:subtitles"], "fix": "..."}, ...}`。これで「`doctor` 全体が `ok` か」と「このマシンで `caption.py` を動かせるか」を分けて確かめられます。Homebrew の標準の `ffmpeg` は、`subtitles`/`drawtext`/`zscale` を使わないツールなら `ok` でも、`caption` の `usable` は `"no"` です。

`doctor --json` の `gpu_encoders` は、この ffmpeg の *ビルド* に、GPU を使うエンコーダー（`nvenc`、`videotoolbox`、`qsv`、`vaapi`、`amf`）のどれが組み込まれているかを示します。読むのは `-encoders` だけです。組み込まれていることはわかりますが、このマシンの GPU やドライバーで実際に使えるかはわかりません（それには実際のエンコードが必要で、`doctor` は行いません）。`ok` やツールの `usable` には影響しません。

ツールが GPU を使うのは、指定したときだけです。使えるのは、Apple Silicon の Apple VideoToolbox と、macOS 以外の NVIDIA NVENC（`h264_nvenc`/`hevc_nvenc`。SDR だけで、`ffmpeg -encoders` に載っているとき）です。指定のしかたは 2 つあります。再エンコードするすべてのツールで使える `--hw`（VideoToolbox では h264/hevc/prores、NVENC では SDR の h264/hevc。AV1 は SVT-AV1 のまま）と、このマシンの既定にする `FFMPEG_SKILL_HW=1` です。`export.py` の納品プリセットだけは、変数では GPU になりません（`--hw` を付けるか、プロジェクト全体なら `render.py --hw`）。例外は、`libx264`/`libx265` の無いビルド（`h264_videotoolbox`/`hevc_videotoolbox` しかない LGPL の ffmpeg）だけです。ほかにエンコーダーが無いので、再エンコードするすべてのツールと `export.py` のプリセットは、`--hw` を付けなくても VideoToolbox を使います。結果に `hw.source: "auto"` と出て、`doctor` は、足りない x264/x265 を「使えない」とはせず `covered_by` に並べます（`--no-hw` なら CPU を指定できます）。

GPU のエンコーダーがビルドに無いときと、VideoToolbox や NVENC がエンコードを受け付けなかったときは、CPU のエンコーダーに切り替え、結果の `hw.fallback`/`hw.notes` に書きます（`h264_nvenc` が載っていても、ドライバーや GPU が受け付けないマシンがあります）。それ以外の ffmpeg の失敗は、やり直さずにそのまま報告します。どの結果にも、実際に動いた `encoder` が出ます（自分ではエンコードしない `batch.py` は、`results` の各行に出ます）。GPU でエンコードしたときは、画質が CRF の指定と同等ではないことを `notes` に書きます。M4 Max で測ると、x264/x265 の `medium` より 2–7 倍速く、同じ SSIM（`tests/bench_vt.py`）でのバイト数は SDR で 1.1–2.9 倍、HDR で 1.9–3.5 倍でした。既定にせず、フラグで選ぶようにしているのはこのためです（`docs/design-decisions.md`）。NVENC は、貢献者が 1 本のクリップで測りました。x264 の 2.7 倍速く、SSIM は少し高く、バイト数は 1.28 倍でした。`doctor --json` の `hw` で、このマシンで使えるか（`platform_ok`。macOS 以外では、ビルドに `h264_nvenc` か `hevc_nvenc` があるか）と、既定になっているか（`default_on`）がわかります。

`doctor` は、FFmpeg のバージョンを、深刻度の高い FFmpeg の CVE をまとめた日付つきの小さな表とも比べます（`doctor --json` の `ffmpeg_security`。出典は [ffmpeg.org/security.html](https://ffmpeg.org/security.html)、2026-10-22 に確認）。ffmpeg-skill は FFmpeg を同梱していないので、お使いのビルドのデコーダーの不具合は、FFmpeg を更新するまで残ります。バージョンが、修正の入った最初のリリースより古いとき（現在は CVE-2026-8461、MagicYUV デコーダーのヒープへの書き込み。8.0.3、8.1.2、9.0 で修正）、`doctor` は stderr に更新のコマンドを添えた `warning:` を 1 行出し、`ffmpeg_security.warnings` にも並べます。これは助言で、失敗ではありません。`ok`、各ツールの `usable`、終了コードは変わりません。ディストリビューションのパッケージ（Ubuntu の `8.0.1-3ubuntu2`、Debian の `+deb13u1`）は、古いバージョン番号のまま修正を取り込んでいることがあります。そのため警告には、ビルドが修正より古いことだけを書き、影響を受けるとは書きません。読み取れないバージョン（`N-12345-g…` のような git のスナップショット）には警告を出しません。表はスキルに同梱してあり、ネットワークからは何も取得しません。

**ローカルの使用記録。既定では無効です。** `FFMPEG_SKILL_USAGE_LOG=1`（または絶対パスのファイル）にすると、ツールを動かすたびに `~/.local/state/ffmpeg-skill/usage.jsonl`（`$XDG_STATE_HOME`。Windows では `%LOCALAPPDATA%`）へ JSON を 1 行足します。中身は `{tool, version, status, kind, reason, flags, seconds, ffmpeg_major}` です。ツール、スキルのバージョン、`completed` か `failed`、失敗の `error.kind` と `error.reason` のコード、渡したオプションの名前（値は残しません）、かかった時間、FFmpeg のメジャーバージョンです。パス、ファイル名、引数の値、文章は記録せず、マシンの外には何も出ません。`npx ffmpeg-skill doctor --usage` は件数を JSON で出します。よければ issue に貼ってください。消すにはファイルを削除します。記録を書き込めないときは stderr に警告を出すだけで、実行は失敗しません。詳しくは [PRIVACY.md](PRIVACY.md#the-usage-record-off-unless-you-turn-it-on)。

<a id="gotchas-and-best-practices"></a>

## 注意点とよいやり方

人のための短い一覧です。エージェント向けの一覧は [SKILL.md](SKILL.md) の「Things that look right but are wrong」に、その理由は [references/gotchas.md](references/gotchas.md) にあります。

- **可変フレームレート（スマホや画面の録画）。** `probe.py` が見つけ、再エンコードするツールはすべて自動で一定のレートにそろえます。`cut.py` はコピーの前にフレームの時刻を調べ、可変のときや、短すぎて判断できないときは、フレーム単位で正確なモードに切り替えます。VFR の映像をコピーで切ると、違うフレームから始まることがあるからです（`--vfr-guard average` は公称と平均のレートが違えば必ず再エンコードし、`--vfr-guard off` はコピーのままにします）。測った平均が半端な値なら、`fit.py input.mp4 --fps 30` でレートを決めてください。
- **劣化なしのカットは、キーフレームの位置にずれる。** ストリームコピーのカットは、指定した位置より最大 1 GOP 早く始まることがあります。`cut.py` は、ずれが 0.5 秒を超えると再エンコードします（上限は `--tolerance` で変えられます）。どうしても劣化なしにしたいときは `--tolerance -1`（可変フレームレートの素材なら `--vfr-guard off` も）を付けます。その場合、カットは直前のキーフレームから始まります。近くのキーフレームは、JSON の結果の `nearest_keyframes` に並びます。それでも `--segments` の結合は、切り直されることがあります。オープン GOP の映像、B フレームのある `.mp4`/`.mov` で 2 つ目以降の区間がキーフレームの間から始まるとき（キーフレームから始めるか、`.mkv` に書いてください）、結合が検査に通らないときです。`.mp4`/`.mov` 1 本のコピーは既定でエディットリストを残すので、映像は指定した位置から始まります。直前のキーフレームからそこまでの映像もファイルに残りますが、MP4 のエディットリストで隠れます。エディットリストを無視するプレーヤーでは見えます（`--no-edit-list` なら、ファイルがキーフレームから始まります）。
- **全体を再エンコードせずに、フレーム単位で正確に切る（H.264）。** `cut.py --smart` は各カット点から次のキーフレームまでだけを再エンコードし、その間の GOP はコピーします。素材のプロファイル、レベル、ピクセル形式、B フレームの深さ、色のタグに合わせます。結果は素材と照らして確かめます（フレームの並び、コピーしたパケット、デコードしたフレーム）。合わせられない素材（HEVC、10 ビット、インターレース、VFR、オープン GOP）は全体を再エンコードし、理由は `smart.reason` に出ます。`probe.py --keyframes-near T` はキーフレームの位置を示します。
- **HDR は HDR のまま。** 素材が HDR（HDR10、HLG、Dolby Vision、BT.2020）なら、ツールは HDR のまま残します。H.264 で納品するときや LUT を使うときは、先に `color.py --to-sdr` で変換してください。`export.py` のプラットフォームのプリセットは SDR で、HDR の入力には警告を出します。
- **ラウドネスの目標。** YouTube と SNS には −14 LUFS / −1 dBTP（`loudness.py` の既定）、ポッドキャストには `-I -16 --tp -1.5`、放送には `-I -23`。−40 LUFS 以下のクリップに入っているのは、話や音楽ではなく部屋の環境音です。上げてもノイズが大きくなるだけです。LUFS と一緒にトゥルーピークも確かめてください。`check.py file --platform podcast` が両方を測ります。
- **アルファは指定したときだけ残り、失われたときは確認済みになりません。** 再エンコードするツールは、既定では不透明な H.264 を書きます。アルファを使う素材（ProRes 4444、QuickTime Animation、PNG、アルファつきの VP9）には、`color.py`、`graphics.py`、`overlay.py` が `--keep-alpha` を受け取り（既定は ProRes 4444、`--alpha-codec qtrle|png|vp9`、`--alpha-mode straight|premultiplied`。`color.py --source-alpha-mode premultiplied` はプリマルチプライドの素材のストレートな色をグレーディングします）、アルファを読み戻します。付けなければ、結果は `verified: false` になり、`alpha` のステップが失敗します。不透明でよいときは `--drop-alpha` を付けます。`background.py --transparent` はグラフィックスを描くキャンバスを作ります。
- **放送の規定レベルは、推測せずに測る。** `check.py final.mxf --levels ebu-r103`（または `bt709`）は、規定範囲（リーガルレンジ）を外れた輝度と色差のサンプルをすべて数え、範囲外が 1 % を超えるフレームが 1 つでもあれば FAIL にします（`--levels-tolerance`）。JSON の `levels` は `--levels-window` ごとの Y/U/V の最小/最大を足します。`color.py --correct --legalize ebu-r103` は、4:2:0 への変換のあとで範囲に収め、エンコード後のファイルを測ります。非可逆のエンコーダーでは、収めたはずのサンプルが少しだけ範囲の外に戻ることがあるので、結果にその数を出します。
- **フレームの変更が先、文字はあと。** 先に字幕やロゴを焼き込んでからクロップやリサイズをすると、フレームの外に出てしまいます。縦横比を変えてから字幕を付けてください。
- **16:9 を 9:16 にクロップすると幅の 70 % を捨てます。** `fit.py --fit crop` は既定で中央を残します。`--crop-x`/`--crop-y` で被写体の方へ寄せるか、`--fit pad --pad-fill blur` でパッドします。決める前にコンタクトシートを見てください。
- **言葉の切れ目で字幕を改行する。** `caption.py`/`graphics.py --wrap phrase`（既定）は、単語の途中やハイフンの前では改行しません。数字 1 つ、かな 1 つ、句読点だけの行も作りません。日本語では、単語の途中より文の終わりや助詞のあとを選びます。冠詞や前置詞で行を終えることもありません。どれも、幅に収まる改行位置の中から選ぶときの優先順位なので、行が広がることも、行数が変わることもありません。`--wrap measured` は幅だけで折り返します。文そのものは書き換えも短縮もしません。タイ語の文字列とカタカナの単語の途中では改行しません（タイ語は言葉の間に空白を書かず、辞書も持っていないので、空白か `|` を入れたところで改行します）。セーフエリアの幅を超える行は、直し方を添えて `overlong` に報告します。
- **長い文に合わせて字幕を小さくする。** プラットフォームの字幕の大きさでは、1 行におよそ 6 em しか入りません。ふつうの文でも 4 行必要になり、そのままでは `--max-lines 2` に収まらず、文の後半が次の字幕に回って遅れて出ます。`caption.py --fit-size`（既定 `auto`）は、字幕を並べる *前に*、すべての字幕が収まるまでサイズを下げます。読める下限はフレームの高さの 4.5 %（`--min-size`、既定 13 ASS 単位）です。明示した `--size` や `brand.json` のサイズは見た目についての指定なので、上書きしません。納品テンプレートが入れるサイズは既定値なので、テンプレートでも文字は小さくなります（値を入れたプロジェクトの `"fit_size": "on"`）。`--fit-size off` ではサイズを変えずに字幕を分けます。収めるために字幕の文を書き換えることはありません。
- **ビートに合わせたカット。** `scenes.py --beats` は、測ったビートを報告します。テンポ、ビートの時刻、確からしさです。確からしさは、自己相関でいちばん強かった周期がほかの周期をどれだけ上回るかと、音の立ち上がり（オンセット）がビートにどれだけ乗っているかから求めます。`cut.py --snap beats`（と、`render.py` のプロジェクトの `"snap"` のブロック）は、イン/アウト点を `--snap-tolerance` の範囲でいちばん近いビートに動かします。動かす先は、オンセットを実際に測れたビートだけです。音楽の鳴っていないところに計算上続くビートには動かしません。`--min-confidence` を下回ると **エラーにします**。話し声や環境音に、ありもしないビートを当てはめないためです。その場合は、一定のビートが無いと報告します。BGM は、渡された WAV/FLAC/MP3（映像なし）のまま測ります。90 と 120 BPM の合成したクリック音では、どのビートもクリックから 1 ms（WAV/FLAC）か 9 ms（MP3）以内でした。`tests/test_analysis.py` では 20 ms 以内を求めています。
- **フィラー。** `silence.py --filler --words transcript.json` は、「um」や「uh」を、無音と同じ仕組みで取り除きます。使うのは、測った単語の時刻だけです。時刻なしで「um」を推測すると、本当の話し言葉まで切ってしまうからです。`like`、`tipo`、`cioè` は、意味のある言葉としても使われるので、組み込みのリストには入れていません。組み込みのリスト: 英語、日本語、韓国語、中国語、スペイン語、ドイツ語、フランス語、ポルトガル語、イタリア語、オランダ語、ポーランド語、ロシア語、トルコ語。ほかの言語では `--filler-words FILE` を使います。Whisper は無くてもかまいません。エンジンが入っていないときに `--transcribe` を使うと、5 つのエンジンのインストール方法を示してエラーになります。
- **まとめて速く処理する。** `batch.py --jobs N` は複数のファイルを同時に処理します。上限は `min(N, cpu_count, 8)` です。`--timeout` は 1 件ごとではなく、全体で 1 つです。1 件ごとの表は、元の順番のままです。`render.py --cache DIR` は、入力と引数が変わっていない段の結果を使い回します。書き出しのプリセットだけを替えたら、書き出しだけをやり直します。キャッシュは指定したときだけ使い、既定の場所はありません。ffmpeg、スキル、契約のバージョンもキーに入れているので、バージョンが変われば使い回しません。
- **オーディオグラム。** `waveform.py --image cover.png`（または `render.py --template audiogram`）は、映像の無いエピソード用に、静止画の上に波形を置いた動画を作ります。フレームは `--platform` で選び、`--title` と焼き込み字幕も付けられます。画像には、手元のファイルを渡します。ネットワークから取得したり、カバーアートを作ったりはしません。
- **カットの確認。** `waveform.py clip.mp4 --at 12.4 --window 2 -o cut.png` は、選んだカットの時刻に印を付けた波形の PNG を書きます。`--at` を繰り返すと、番号つきの画像になります。編集後のファイルを見るときは、書き出したファイルでの時刻を指定します。
- **字幕とタイトルの絵文字。** `caption.py`/`graphics.py --emoji-assets DIR` は、絵文字ごとの PNG（Twemoji の名前 `1f389.png`、または Noto の `emoji_u1f389.png`）を文字の上に合成します。drawtext はカラー絵文字のフォントを読めません。フォントが入っていても、libass がカラーで描けるとは限りません。描けるかどうかは、`doctor --json` の `fonts.emoji` で、実際に描いて確かめた結果がわかります。PNG を渡さなかったときは、どう描いたかが結果の `emoji.mode` に出ます。libass がカラーで描いたときは `color`（そのビルドで `--emoji mono` を指定したときも、警告つきで `color`）、単色で描いたときは `mono`、絵文字を文から除いたときは `none` です。描けるフォントが無くて除いたときは `emoji_not_drawn` の警告が付きます。`--emoji none` で除いたときは、情報の行だけです（絵文字だけの `graphics.py` のタイトルはエラーになります）。何もダウンロードしません。
- **タイトルとロワーサードで、インド系の文字とタイ文字を正しく描く。** `graphics.py` はデーヴァナーガリー、ベンガル、タミル、タイ、ラオの文字を自動で libass で描きます（`text_renderer: "ass"`）。drawtext は母音記号の並べ替えや記号のまとめ直しをしないからです。アラビア文字とヘブライ文字は fribidi のあるビルドなら正しく描けます。こうした文字に `--text-render drawtext` を指定するとエラーになります。間違った形では描きません。
- **ラテン文字以外は文字体系でフォントを選ぶ。** 日本語、中国語、韓国語、アラビア語、ヘブライ語、デーヴァナーガリー、タイ語、キリル文字、ギリシャ文字の字幕、タイトル、重ね合わせでは、その文字を含むフォントファイルを自動で探します。見つからなければ、文字化けした四角（豆腐）を描かずにエラーにします（`kind: input`）。このマシンでどの言語を描けるかは、`doctor --json` の `fonts.scripts` でわかります。`--lang ja|ko` は漢字だけの文の言語を決め、`--lang zh-TW`（または `zh-HK`、`zh-Hant`）は繁体字の書体を選びます。明示した `--font`/`--font-file` は常にそのまま使います。
- **無音が見つからない？** 既定のしきい値は −35 dBFS です。ツールは、いちばん静かな区間のピークと、その区間を無音として拾える `--threshold`（ピークの 3 dB 上。例: `silence.py --threshold -26`）をヒントに出します。切る前に `--list` で区間を確かめるか、`--min-silence` を短くします。
- **同期の結果には確からしさが付く。** 0.3 未満か、ずれが分析した範囲の端に近いときは、おそらく間違いです。`--analyze-seconds` を広げるか、手をたたいた音など、両方に入っている目立つ音を探してください。別々の機器で 10 分を超えて録ったものには `sync.py --fix-drift` が必要です。
- **変わった名前のファイルや使えない入力は、ffmpeg に渡す前に見分ける。** `a%20b.png` や `logo%d.png` という名前の静止画はその 1 ファイルとして読みます。コロンを含む相対パスの字幕、LUT、フォントも動きます（`--srt ./a:b.srt`）。`-` で始まる名前の入力はファイルとして読みます（`--` のあとか、`./-name.mp4` として渡す）。空のファイル、ディレクトリ、メディアではないファイル、読む権限の無いファイルは、それぞれの `error.reason`（`input_empty`、`input_is_directory`、`input_not_media`、`input_permission_denied`）とヒントを付けてエラーにします。この FFmpeg のビルドで書けない拡張子の出力（`out.xyz`）も、何かを動かす前にエラーになります（`output_extension_unknown`）。ドライランでも同じです。
- **出力を勝手に上書きしない。** 出力先に同じ名前のファイルがあると、何かを動かす前にエラーになります（`kind: input`、`error.reason: output_exists`）。置き換えるときは `--overwrite` を付けます。
- **起きたことはすべて記録する。** エラーには `error.reason` と `error.details` が付きます。古い出力のロックの引き継ぎ、ロックなしの実行、変わっていないかを確かめられなかった計画の入力、代わりの処理（奇数サイズのフレームを偶数にした、フォントを替えた、SVT-AV1 の代わりに libaom を使った）、飛ばした手順、すべての警告は、`diagnostics` と stderr に出ます（コード: `json_output.diagnostic_codes`）。文字を描くツールは、使った書体の名前を `font_used` に書きます（その書体に無い字形を libass が別の書体で描いたときは、その書体の名前は出ません）。計画を実行できなかったときと、ロックを引き継いだときは、監査ログにも 1 行足します（`<plan>.audit.jsonl`、または `render.py --audit-log FILE`）。品質が落ちた結果や一部だけの結果は、それがわかるように書きます。`render.py` の `verified` は、すべての段を合わせた判定です。測れなかったラウドネスや、作れなかったレポートの節は、失敗した検証のステップになります。`export.py` は切り詰めたことを `trimmed` に、`multicam.py` は実際に使ったカメラを `cuts` に書きます。`batch.py` の行には、失敗した手順の `error` と `verified` があり、Ctrl-C で止めたあとも、すべての入力に 1 行ずつ残ります。
- **長いマスターには、長い `--timeout` を。** 既定は ffmpeg の呼び出し 1 回あたり 1800 秒で、動かなくなった ffmpeg を止めるためのものです。1080p の 1 時間を既定のプリセットで丸ごと再エンコードすると、4 コアのマシンではこれを超えました（[1 時間の収録](#a-one-hour-recording) を参照）。`--timeout 0` かもっと大きな値、または `--fast` を付けてください。分析とストリームコピーのカットは、これよりずっと短く終わります。
- **手順が多いときは、1 つのプロジェクトに。** 再エンコードを 3 回手でつなぐと画質が落ち、あとから直すのも大変です。`render.py` は、1 つの JSON ファイルから編集全体を動かします。`--dry-run` なら、何かを書く前に、動かす ffmpeg のコマンドをすべて見られます。段ごとに、速いプリセットで中間ファイルを 1 つずつ書きます。ただし、切っていない 1 本のクリップをプラットフォーム向けに書き出すプロジェクトは、段の内容が許せば 1 回だけエンコードします（`render_path`）。

<a id="faq"></a>

## FAQ

<a id="can-i-pass-raw-ffmpeg-arguments-or-a-filter_complex"></a>

### ffmpeg の引数や filter_complex をそのまま渡せますか？

渡せません。フィルターグラフ、`-vf` の文字列、そのほかの ffmpeg のオプションを引数として受け付けるスクリプトは、1 つもありません。操作はどれも 1 つのスクリプトで、引数は argparse で決めてあります。`contract --json` と MCP の `inputSchema` は、その argparse のパーサーから作ります。スクリプトとずれると CI が失敗します。ツールに必要なフィルターがビルドにあるかは、`doctor` が `ffmpeg -filters`（と `-encoders`、`-bsfs`）を読んで、作業の前に報告します。MCP は `argv` の配列を受け付けますが、中身は指定したスクリプトの CLI のフラグです。ffmpeg のコマンドラインでも、シェルのコマンドでもありません。

<a id="what-if-i-need-an-option-no-tool-exposes"></a>

### どのツールにも無いオプションが必要なときは？

すぐに使いたいときは、スキルを通さずに FFmpeg を直接動かしてください。スキルで使えるようにしてほしいときは、issue に、FFmpeg のオプション、どんな映像に使うか、どんな結果がほしいかを書いてください。新しいオプションは、決まった型のフラグとしてテストと一緒に追加します。追加すると、同じ契約から CLI と MCP のスキーマにも入ります。

<a id="why-41-tools-isnt-that-overkill"></a>

### ツールが 41 個は多すぎませんか？

作業ごとに 1 つのツールにしています。約束する結果が作業ごとに違い、ツールは実行後にそれを測るからです。`loudness.py` は、統合ラウドネスとトゥルーピークを測り直します。`cut.py` は、カットがキーフレームまでどれだけずれたかを報告します。`silence.py` は、残した区間を返します。`export.py` は、プリセットの最大の長さを確かめます。ツールが値を読めなければ、そのステップは `not_measured` として失敗になり、合格にはなりません。ツールを 1 つにまとめて「モード」のフラグで切り替えても、スキーマの大きさは変わらず、検査はあいまいになります。

エージェントが 41 個のスキーマを読むわけではありません。MCP の `tools/list` に並ぶのは、コアの 12 個（下の太字）です。残りの 29 個は、必要になったときに `tools/call` で名前を指定して呼びます。`FFMPEG_SKILL_MCP_FULL=1` なら 41 個すべてが並びます。グループは [ツール](#tools) と同じです。

| グループ | MCP の既定 / すべて | ツール |
|---|---|---|
| Analysis and inspection | 2 / 3 | **probe**, **look**, scenes |
| Editing | 3 / 23 | **cut**, **fit**, **silence**, join, cropdetect, deinterlace, denoise, redact, sphere, straighten, insert, background, reverse, stabilize, sequence, waveform, freeze, pad, speedramp, loop, broll, metadata, grid |
| Audio | 2 / 3 | **audio**, **loudness**, sync |
| Picture | 2 / 4 | **caption**, **graphics**, overlay, color |
| Delivery | 2 / 4 | **export**, **check**, proxy, report |
| Orchestration | 1 / 4 | **render**, batch, multicam, verify |
| **Total** | **12 / 41** | |

残りの 29 個が無いと、エージェントはその作業のために ffmpeg のコマンドを自分で書くことになります。間違えても、終了コードが 0 のことがよくあります。

- `stabilize.py` は vidstab を 2 回に分けて動かします。2 回目には、1 回目が書いた変換のファイルが必要です。
- `color.py` は、HDR から SDR へ変換するフィルターの並びを組みます。色のタグが間違っていても実行は終わり、映像が白っぽくなります。
- `join.py` は、サイズ、フレームレート、音声のレイアウトが違うクリップの間にもトランジションを入れます。手でやるなら、先にそろえておかないと xfade が失敗します。
- `sync.py` と `multicam.py` は、2 つの収録のずれを音声の相互相関で見つけます。このずれを測る ffmpeg のフィルターはありません。

ツールが実行したと記録したコマンドは、すべて `--json` の `commands` にあります（`batch.py` は手順のコマンドを並べません。測定のコマンドは、ツールが記録したものだけが並びます）。シェルの引用符つきなので、貼り付ければもう一度実行できます。ただし、ツールが実行中に作り、終わるときに消したファイル（concat のリスト、ffmetadata のファイル、drawtext の文字のファイル、2 パスのログ、段の中間ファイルなど）を使う行は、そのままでは動きません。ファイルを書くツールに `--dry-run` を付けると、出力を書かずにコマンドを表示します（ドライランでも測定を動かすツールがあり、`verify.py` は `--dry-run` を無視します。下を参照）。

<a id="are-the-41-tools-fixed-commands"></a>

### 41 個のツールは決まったコマンドですか？

いいえ。どのツールも、決まった型のフラグ（時間、サイズ、`--codec`、`--quality`、プラットフォーム、字幕のスタイル）を受け取ります。そして、そのフラグと、入力を調べた結果（サイズ、フレームレート、色のタグ、音声のレイアウト）から ffmpeg のコマンドを組みます。そのため、同じフラグでも、クリップが違えばコマンドが変わることがあります。どのツールをどのフラグで使うかは、依頼ごとにエージェントが選びます。ffmpeg の引数をそのまま渡すことはできません（[上](#can-i-pass-raw-ffmpeg-arguments-or-a-filter_complex) を参照）。

<a id="can-i-run-the-same-edit-on-the-next-clip"></a>

### 同じ編集を次のクリップにもかけられますか？

はい。実行した内容を残しておき、入力だけを変えます。ツールが使い回し用のプリセットを自動で保存することはありません。

- **ツール 1 つ:** 同じフラグで、新しい入力に対してもう一度実行します。そのクリップに合わせてコマンドを組み直すので、サイズ、フレームレート、音声のレイアウトが違っても扱えます。
- **編集全体:** その `project.json` を残し、クリップのパスを書き換えて `render.py` を実行します（先に `--dry-run` を付ければ、実行する予定のコマンドを読めます）。
- **フォルダーのクリップ:** `batch.py` が、手順のレシピかプロジェクトを、すべてのファイルに順にかけます。キャッシュもあります。
- **コマンドそのもの:** `--dry-run` で表示され、`--json` では `commands` に並びます（例外は上のとおり）。最初のクリップのサイズ、フレームレート、長さに合わせて組んだものです。別のクリップに貼り付けると、ツールを実行し直せば起きない間違いが起きることがあります。
- **`--plan FILE`** は、ドライランの内容をあとで使うために保存します。ただし、入力のファイルと結びついています。入力のフィンガープリントが変わると、`render.py FILE` はエラーになります。同じファイルに同じ編集をあとでかけるためのもので、次のクリップには使えません。

<a id="what-does-verified-check-and-what-can-it-not-tell-me"></a>

### `verified` は何を確かめ、何がわからないのですか？

`verified` が確かめるのは、ファイルから測れることです。どのツールも出力を測り直します。調べるのは、ファイルの基本情報（開けるか、長さ、コーデック、サイズ、フレームレート）と、そのツールが約束する結果です。たとえば、`loudness.py` や `export.py` のあとのラウドネスとトゥルーピーク、指定した長さとの差です。`cut.py`、`join.py`、`export.py` では、ストリームの数、映像と音声が終わる位置、すべてのストリームの始まりと終わりをデコードできるかも調べます。`check.py` は、プラットフォームの制限に合っているかを判定します。値を読めなければ、そのステップは `not_measured` として失敗になり、合格にはなりません。

見た目や聞こえ方がよいかはわかりません。ファイルを書くツールはどれも、測らなかったことを `unverified` に並べます。たとえば、`picture_content`（フレームに何が映っているか）、縦横比を変えたあとの `subject_framing`、字幕とタイトルの `legibility`、測らなかったところの `rendered_placement`（字幕の焼き込み、重ね合わせ、グラフィックスのテンプレートは、描いた位置を `placement` に出します。`render.py` は出しません）、色の変換のあとの `grade_look`、無音のカットのあとの `removed_span_content`（取り除いた区間に話し声があったか）、`mix_balance`、`lip_sync` です。こうしたことは、`look.py` でフレームを見て（コンタクトシート、またはプラットフォームの UI の位置を示す `--safe`）、結果が示すところを聞いて確かめてください。`silence.py` は、すべてのカット点のレベルを並べます。息や語尾を切ったかもしれないカットは、`cut_warnings` に出ます。

動画 1 ファイルの納品（GIF を除く）では、次のどれかに当たると失敗になります。あるはずの映像か音声のストリームが無い。映像のコーデック、寸法、固定のフレームレートがプリセットと違う（編集用のマスターでは、プロファイルとピクセル形式も見ます）。長さかファイルサイズの上限を超えている。
失敗しても、書き出したファイルは原因を調べるために残します。プラットフォームのプリセットがラウドネスを決めているときは、ラウドネスの検査に失敗すると、書き出しは確認済みになりません。音量をそろえるか、やり直すかは、呼び出し側が決められます。

`check.py --content` は、黒いフレーム、止まった映像、閃光、抜けたり繰り返されたりしたフレーム、無音、音切れを探します（該当するストリームがあるとき）。測れなかった項目は WARN の行に出るので、見てください。
納品テンプレートは、書き出したファイルにこの検査を既定で行います。1 本の書き出しでは、検査の段まで進むと、結果の行が `check.checks` に入ります。ドライランは `check_dry_run` を記録し、`check` は null のままです。実際の検査では、デコードの時間が余分にかかります。わざと検査を外すときは、`--write-project` でテンプレートに値を入れ、書き出す前にプロジェクトへ `"check": {"platform": "...", "content": false}` を書きます。検査に失敗したあとは、別の出力先を選ぶか、残ったファイルを置き換えてよければ `--overwrite` を付けます。書き出しの FFmpeg のコマンドは JSON の `commands` に、1 本の書き出しでの内容の検査のコマンドは `check.commands` に並びます。SNS パックは、出力ごとの判定を報告します。1 つのファイルのすべての行とコマンドを見るには、そのファイルに `check.py FILE --platform NAME --content` を実行します。
別々に録った素材では、`sync.py` が音声のずれを測ります。時間とともに広がるずれ（ドリフト）も測るには、`--fix-drift` を付けます。短い収録や、確からしさの低い収録では測れないことがあります。
口の動きと音が合っているかは、納品するファイルを見て、聞いて確かめてください。

書き出しで映像をプリセットのフレームに収めたときは、余白、ぼかしの背景、クロップの矩形が `picture` に出ます。測れなかったときは、`measured: false` と理由が出ます。プロジェクトの書き出しでは、収める段と書き出しの段の結果が `stage_pictures` に、最終のフレームの結果が（あれば）`picture` に入ります。ドライランでは、どちらも出ません。

コンタクトシートは、1 つのファイル全体を見渡すためのものです。カットの最初のフレームを確かめるには、素材で指定した位置と、出力の先頭を並べます。
`python3 scripts/look.py source.mp4 --at 12.5 --compare cut.mp4 --compare-at 0 -o start.png`
PNG を開いて、2 つのフレームを見比べます。カットが複数あるときは、2 つの時刻のフラグを繰り返して、素材のイン点と出力での位置を組にします。

<a id="how-do-i-finish-a-vertical-crop-for-reels"></a>

### Reels 用の縦型動画はどう仕上げますか？

1920×1080 の素材なら、下の最初のコマンドで中央を **608×1080** に切り抜きます。
次に Reels のプリセットが、納品用の **1080×1920** に拡大し、必要なら音量を補正します。納品までを 1 つのプロジェクトで行うには、`render.py --template reels` を使います。

```bash
python3 scripts/fit.py source.mp4 --aspect 9:16 --fit crop -o vertical.mp4
python3 scripts/export.py vertical.mp4 --preset reels -o reels.mp4
python3 scripts/check.py reels.mp4 --platform reels
```

書き出しの結果に `loudness` があるとき、`lufs` は書き出したファイルの測定値です。測れなければ `null` です。`loudness.normalized` は、書き出しで補正したかどうかです。`loudness.ok` は、目標に合っているかを true か false で示します。判定できなければ `null` です。プラットフォームのプリセットは、目標から外れていれば既定で補正します（`--no-normalize` を付けると、測って報告するだけです）。`--no-normalize` で外れていたときは、警告に出る `loudness.py` のコマンドを使ってください。
無音のトラックは、音の入った素材に替えるまで補正できません。

<a id="are-silence-removal-and-captions-stable"></a>

### 無音の削除と字幕は安定していますか？

はい。いちばんよく使われるツールで、プルリクエストと `main` への push のたびに、Linux、macOS、Windows の FFmpeg 6.1 から 9 でテストしています。無音の位置がわかっている 20 のテストファイルでは、`silence.py` の見逃しは 0 で、残った無音は最大 1 ms でした（[実際の映像でのテスト](#tested-on-real-footage) を参照）。カットの前後には `--margin` 秒の余白を残します。既定は 0.2 秒です。語尾が消えていく話し方なら 0.3 秒に上げてください。`--speech-aware` は、文の途中の短い息つぎを残します。フィラーを取り除くのは、単語の時刻を測ってある（`--words` か、手元での `--transcribe`）ときだけで、推測はしません。`--timemap` は、残した区間と取り除いた区間が素材と出力のどこにあるかを書き出します。字幕の時刻を合わせ直すのに使えます。`--threshold` が高すぎて息や弱い語尾に切り込んだときは、そのカットに警告が出ます。

`caption.py` は、SRT/ASS を映像に焼き込むか、切り替えられる字幕トラックとして入れます。文字の大きさはプラットフォームのセーフエリアに合わせ、その文字を含むフォントを選びます（日本語、中国語、韓国語、アラビア語、タイ語、ヒンディー語など）。FFmpeg の `subtitles` フィルター（libass）が必要です。このビルドにあるかは `doctor` でわかります。配置と読みやすさは `unverified` に並ぶので、納品の前にコンタクトシートを見てください。文字起こしは、手元に入れたエンジンで動きます。初回は、モデルをダウンロードすることがあります。

<a id="vietnamese-captions"></a>

#### ベトナム語の字幕

ベトナム語を描けるフォントがあるかは、`doctor --json` → `fonts.scripts.vi` で確かめます。
見直しの済んだ UTF-8 の字幕を焼き込むには、`caption.py input.mp4 --srt vi.srt --lang vi` を使います。
言語の指定が無い字幕でも、よく使われるベトナム語の声調記号があれば、対応するフォントを探します。
手元で音声認識をするには、`caption.py input.mp4 --transcribe --lang vi --engine faster-whisper --model base` を使います。
多言語の Whisper のモデルを使い、納品の前に文字起こしを見直してください。
ベトナム語の回帰テストで確かめているのは、フォントの選択と、SRT からの焼き込みです。

<a id="which-engine-provides-word-timestamps-for-karaoke"></a>

### カラオケの単語の時刻はどのエンジンが出しますか？

`caption.py --transcribe --karaoke` では、音声認識エンジンに単語の時刻を出させ、ハイライトをそれに合わせます。`--engine auto` では、条件に合う英語の音声なら、先に Parakeet を使うことがあります。Whisper のエンジンは、whisper.cpp、faster-whisper、OpenAI Whisper の順に選びます。エンジンが単語の時刻を出さなかった字幕では、ハイライトの時刻は推定になり、その字幕の数が結果の `notes` に出ます。エンジンを自分で選ぶには `--engine`、モデルを選ぶには `--model` を使います。初めて使うモデルをダウンロードするエンジンもあります。whisper.cpp には、手元のモデルファイルが必要です。

Whisper が起動できるかとエラーは、`doctor --json` の `speech_engines` でわかります。faster-whisper の項目には、読み取れれば PyAV のバージョンも出ます。この確認では、モデルを読み込みません。モデルがあるか、単語の時刻を出せるかは、文字起こしをするときにわかります。

<a id="how-well-does-hdr-to-sdr-work-and-what-should-i-watch-for"></a>

### HDR から SDR への変換はどのくらい使えますか？何に気をつければよいですか？

`color.py --to-sdr` は、PQ（HDR10）、HLG、iPhone の Dolby Vision 8.4 を、トーンマッピングで SDR BT.709 に変換します（`zscale` と `tonemap`。既定は `hable` で、`--tonemap` で `mobius`、`reinhard`、`clip`、`linear`、`gamma` も選べます）。明るさの方式が SDR のままの BT.2020 の映像では、色域だけを変換します。気をつけることは 4 つです。

- `zscale`（libzimg）が必要です。Homebrew の標準の `ffmpeg` には無いので、`ffmpeg-full` を使ってください（keg-only です。`PATH` に通す方法は [インストール](#install) を参照）。あるかどうかは `doctor` でわかります。
- `--peak`（既定 1000 nits）は、PQ の素材でいちばん明るいレベルです。ここが SDR の白になります。素材をマスタリングしたときの明るさ（MaxCLL かマスタリングのピーク）に合わせてください。高すぎると映像が暗くなり、低すぎるとハイライトが飛びます。HLG のピークは常に 1000 nits なので、`--peak` は使いません。
- トーンマッピングの仕上がりは、見て決めるものです（結果にも `unverified` の `grade_look` として出ます）。`look.py` でフレームを比べ、肌や空がおかしければ別の `--tonemap` を試してください。
- どこでも再生できればよいだけなら、変換しなくてよいことがあります。`--strip-dovi` は、iPhone のクリップから Dolby Vision のレイヤーを取り除き、HLG の映像をストリームコピーで残します。

<a id="how-does-ffmpeg-skill-compare-with-remotion"></a>

### ffmpeg-skill と Remotion はどう違いますか？

ffmpeg-skill は、手元にある映像を、このマシンの FFmpeg で編集します。ツールの引数は、機械で読める契約（`contract --json`）になっています。Remotion は、React のコンポーネントから映像を作ります。2 つは一緒に使えます。このリポジトリから Remotion を呼ぶことはなく、Remotion が書いたファイルはふつうの入力として扱います（`probe.py`、`cut.py`、`fit.py`、`export.py`、`check.py`）。2 つをつなぐのが [`remotion-ffmpeg-skill`](https://github.com/kajisho5/remotion-ffmpeg-skill) です。このリポジトリのツールで映像を測り、その値をもとに Remotion でグラフィックスを描き、最後にまたこのリポジトリのツールで検査と書き出しをします。両方を入れてください（`npx ffmpeg-skill`、続けて `npx remotion-ffmpeg-skill`）。ほかのスキルと同じで、向こうがこのツールを呼び、こちらから呼ぶことはありません。HyperFrames は HTML から映像を作るもので、関係は Remotion と同じです。HyperFrames が書いたファイルも、ふつうの入力として扱えます。

<a id="does-it-validate-the-filter-graph-before-running"></a>

### 実行の前にフィルターグラフを検証しますか？

しません。`--dry-run` は、ファイルを書くツールが動かす予定の ffmpeg のコマンドを表示するだけです。ffmpeg を起動しないので、フィルターグラフが正しいかは確かめられません。

**ドライランがすること、しないこと。** 入力のファイルがあれば、ffprobe で調べます。まだ無いパスは測らず、仮の値（0×0、長さ 0）を使います。そこから出た数は測定値ではありません。出力先に同じ名前のファイルがあると、`--overwrite` を付けない限り、ffmpeg の前にエラーになります（`kind: input`）。入力と同じファイルを出力にすると、`--overwrite` を付けてもエラーです。メディアファイルは書かれず、`verified` は false です（`--plan FILE` は計画の JSON を書きます）。

**計画は、結果の約束ではありません。** `cut.py` のストリームコピーの計画では、実行時に再エンコードになりうる理由が `possible_reencode_reason` に出ます（`tolerance`: コピーがどこから始まるかは、書き出したファイルを測るまでわかりません）。`render.py` は、実際の実行でも最初にドライランをします。ある段に必要なフィルターやエンコーダーがビルドに無ければ、最初の段をエンコードする前に、ドライランと同じエラーになります。

**ドライランでも測定するツール。** `probe`、`check`、`sync`、`multicam`、`scenes`、`cropdetect`、`report`、`silence`、`loudness`、`stabilize` は、測定はして、ファイルは書きません。`silence` に `--transcribe`（`--filler` か文のフラグと一緒に）を付けると、音声認識エンジンも動き、モデルをダウンロードすることがあります。`overlay` は、FFmpeg 8.0、8.0.1、8.1.0 では複数行の `--text` を 1 行ずつ描くので、その行を、生成したフレームと drawtext 1 回で測ります。`--auto-chapters` を付けた `metadata` と、`--snap beats` を付けた `cut` は、測定のために入力をデコードします。`render` と `batch` は、各段や各手順をそれぞれのドライランとして動かします。測定する段は、入力のファイルがあれば測ります。実際の実行でキャッシュを使う段や項目は、ドライランでも動かしません（`render` の `cache.would_hit`、`batch` の行の `cached: true` と、保存したときの測定と確認の結果でわかります）。`verify` は `--dry-run` を付けても無視します。検査はそのまま動き、結果には `dry_run: false` と出ます。

**`--plan FILE` は、そのドライランを書いたものです。** 中身は、実行する予定の argv、コマンドの行、存在する各入力のフィンガープリント（サイズと、最初と最後の 8 MiB の sha256）です。`render.py` と `verify.py` には `--plan` を付けられません。`render.py FILE` は、フィンガープリントが合うときだけ計画を実行します。合わなければエラーになり、各入力の期待した値と実際の値が `error.details` に入り、`<plan>.audit.jsonl` にも記録します。実行するのは記録した ffmpeg の行ではなく、記録した argv でもう一度動かすツールです。このときに `--dry-run` を付けると、表示だけになります。

`doctor` は、契約に書いてあるフィルター、エンコーダー、ビットストリームフィルターがこのビルドにあるか（`ffmpeg -filters`、`-encoders`、`-bsfs`）と、入っているフォントを報告します。一覧に名前があっても、組んだグラフが動くことを確かめたわけではありません。GPU のエンコーダーが並んでいても、エンコードできるとは限りません。

<a id="can-it-remove-burned-in-subtitles-or-logos"></a>

### 焼き込まれた字幕やロゴを消せますか？

位置がわかっていて、クリップの間ずっと動かない矩形なら、`redact.py --mode delogo`（ffmpeg の `delogo` フィルター）で、周りの映像を使って埋められます。縁の 1 px から混ぜるだけで、消した部分を描き直す（インペインティング）わけではありません。動くロゴや、位置の変わる字幕には使えません。同じ矩形を、`--mode blur` や `--mode pixelate` で隠すこともできます。3 つとも、矩形を自動で見つけることはできません。`delogo` では、矩形をフレームの端から 1 px 以上内側に取ってください。扱えるのは 8 ビットの YUV だけなので、HDR や 10 ビットの素材は、先に `color.py --to-sdr` で変換しないとエラーになります。

<a id="does-it-auto-track-faces-or-subjects-for-reframing"></a>

### 縦横比を変えるとき、顔や被写体を自動で追いますか？

追いません。`fit.py --fit crop` が残すのは固定の窓 1 つです。`--crop-x` と `--crop-y` を付けなければ中央になります。顔や被写体を見つける機能はありません。

動く被写体を追うには、窓の軌跡を渡します。`--crop-path FILE` は、時刻ごとの窓の位置（detection-skill の `reframe@1` の文書か、`{"width", "height", "points": [{"t", "x", "y"}]}`）を受け取り、それに沿って窓を動かします。ショットの境目では、窓も切り替わります。位置を測るのは、別のツールの仕事です。軌跡が無ければ、被写体が動くところでクリップを分け（`cut.py`）、区間ごとに `--crop-x` を決めて、`join.py` でつなぎます。

動きや輪郭の細部が窓の外に出た時刻は、`crop_check.review_points` でわかります。その画面を見るには、そこにある `output_time_estimate` を `look.py OUTPUT --at TIME` に指定します。`fit.py --rect` は、渡した矩形をそのまま切ります。`cropdetect.py --motion-centre` は、動きの中心を 1 秒ごとに報告します。`sphere.py` は、360 度の映像から、指定した向きを切り出します。被写体がうまく収まっているかは、目で確かめてください。

<a id="does-it-encode-on-the-gpu"></a>

### GPU でエンコードしますか？

GPU は要りません。指定しない限り、ツールは CPU でエンコードします。指定のしかたは `--hw`、`FFMPEG_SKILL_HW=1`、`FFMPEG_SKILL_ENCODE` の `hw=1` の 3 つです（ビルドによる例外が 1 つあり、下に書きます）。ffmpeg-skill が言語モデルを動かすことはありません（[動作環境](#requirements)を参照）。

ツールが使う GPU のエンコーダーは、Apple Silicon の Apple VideoToolbox（h264、hevc、prores）と、macOS 以外の NVIDIA NVENC（`h264_nvenc`/`hevc_nvenc`。SDR だけで、HDR の素材は CPU のまま）です。`--hw` は、その呼び出しだけで使います。`FFMPEG_SKILL_HW=1` は、再エンコードするすべてのツールの既定にします。ただし `export.py` の納品プリセットは対象外で、`--hw` を別に付けます（プロジェクト全体なら `render.py --hw`）。AV1 は SVT-AV1 のままです。QSV、VAAPI、AMF は、ffmpeg のビルドに入っていれば `doctor --json` の `gpu_encoders` に出ますが、それでエンコードするツールはありません。

指定しなくても GPU を使う例外は、コーデックごとに決まります。Apple Silicon で、ffmpeg のビルドに `libx264`（または `libx265`）が無く、`h264_videotoolbox`（または `hevc_videotoolbox`）があるときは、H.264（または HEVC）を `--hw` なしでも VideoToolbox でエンコードします。`export.py` のプリセットも同じです。`silence.py --profile` / `verify.py --profile` による pacing `.mp4` の納品と検証は対象外で、`libx264`（HDR の素材では `libx265`）を直接使います。結果の `hw.source` は `"auto"` になります。`--no-hw` を付ければ、CPU のエンコーダーを指定できます。

ハードウェアやドライバーがエンコードを受け付けなかったときは、CPU でエンコードし直し、結果の `hw.fallback` に出します。GPU でエンコードしたときは、CPU のエンコードと同じではないことを `notes` に書きます。

<a id="ffmpeg-compatibility"></a>

## FFmpeg との互換性

必要なのは FFmpeg 6.1 以上と Python 3.10 以上（標準ライブラリだけ）です。`ffmpeg`/`ffprobe` のバージョンが 6.1 より古いと読めるときは、どのツールもエラーになります（`kind: missing_tool`、`error.reason: ffmpeg_unsupported`）。バージョンがリリース番号でない git のビルドは、エラーになりません。`doctor` は、対応していない FFmpeg や Python を `unsupported` に並べて `ok: false` にします。CI がプルリクエストごとに動かしているのは、FFmpeg 6.1（Ubuntu 24.04 の apt）、7.1（Debian trixie の apt）、8.x（macOS の Homebrew）、9.x（Windows の gyan.dev）、8.0.1（Ubuntu 26.04 の apt）です。Python は 3.10 と 3.13（対応範囲の両端）です。機能の一覧を読むパーサーは、次のビルドの出力で確かめてあります。

| FFmpeg | `-filters` の行の並び | 出どころ |
|---|---|---|
| 6.1.1 | フラグが 3 文字: `..C acompressor A->A` | Ubuntu 24.04 の apt（実際の出力） |
| 7.1.x | 6.x と同じ | CI のコンテナの Debian trixie の apt（と、tests/ に手で作った試験データ） |
| 8.1.2 | フラグが 2 文字: `TS aap AA->A`、3 文字の凡例、`------` の区切り | macOS の CI ランナーの Homebrew（実際の出力） |
| 9.0.1 | 8.x と同じ、CRLF | Windows の CI ランナーの gyan.dev のビルド（実際の出力） |

FFmpeg 8 で、`ffmpeg -filters` のフラグの列が短くなりました。行は入出力の指定（`A->A`、`AA->A`、`|->V`、`N->N`）で見分けるので、フラグの幅、凡例、区切りが変わっても読めます。それでも読めない一覧は、`missing` ではなく `unknown` になります。実際の出力は、どこで取ったかの記録と一緒に [tests/fixtures/](tests/fixtures/README.md) にあります。CI は各ランナーの一覧と `doctor --json` を成果物としてアップロードするので、形式が変わっても、問題が出る前に気づけます。

<a id="tested-on-real-footage"></a>

## 実際の映像でのテスト

**何をどこでテストしているか。** 契約とテスト一式（`tests/test_contract.py` と `tests/test_all.py`）は、プルリクエストごとに Linux、macOS、Windows で動きます。`tests/test_all.py` は、ツールのグループごとに分けたモジュール（`test_analysis.py`、
`test_editing.py`、`test_audio.py`、`test_picture.py`、`test_delivery.py`、
`test_orchestration.py`、`test_accel.py`、`test_asr.py`、`test_cut_copy.py`、`test_guards.py`、`test_benchmarks.py`）を、`tests/_fixtures.py` の共通の映像でまとめて動かします。POSIX のシェルを使う一部のテストだけは、Windows では動きません（[Development（英語）](README.md#development) に一覧があります）。
実機で撮った素材（`tests/corpus.py`）でのテストは、Linux と macOS で動かしました。Windows では、まだ全部を動かしていません。メンテナー以外の人が Windows にインストールした結果も、まだ確かめられていません。どちらも [issue #143](https://github.com/kajisho5/ffmpeg-skill/issues/143) で追っています。下の数字は Linux（書いてあるところでは macOS も）で測ったもので、すべての OS のすべてのファイルで同じになるという意味ではありません。

| 結果 | 測定 |
|---|---|
| **92 / 92** | 10 ファイルの実機のコーパス（GoPro、DJI、Dolby Vision を含む iPhone、Android の画面録画、HDR10、24p、Tears of Steel）での検証のステップ。0.8.0、ffmpeg 6.1 で測定 |
| **40 / 40 が 10 ms 以内** | `sync.py` のずれの検出。実際の会話と音楽で、±30 秒のずれに音量、ノイズ、EQ の変化を加え、120 秒の窓（最大の誤差 1.1 ms）。60 秒の短い窓では 95 % が 10 ms 以内で、外れた 5 件のうち 4 件は、確からしさの低さで見分けられました（3.8.8 までの計算方法での値。方法を変えてからは測り直していません） |
| **無音の見逃し 0** | `silence.py`、無音の位置がわかっている 20 のケース、残った無音は 1 ms 以下 |
| **F1 0.97** | `scenes.py`、1 テイクどうしの間の 53 のハードカット、既定のしきい値で適合率 0.95、再現率 1.00 |
| **サンプル単位で正確** | WAV、FLAC（44.1 kHz）、AAC → WAV での `cut.py --accurate`。WAV のストリームコピーは 2 ms 以内。AAC の出力は、エンコーダーが先頭に加える無音（プライミング）の分だけ +21 ms で、`codec_frame` として報告します |
| **72 件中 71 件** | スキルを使った小型モデル 3 つが、ふつうの依頼 24 件を処理した結果（4.4.1、2026-11-21）。ツールの呼び出しは 1 件あたり 6.5 回。FFmpeg だけでは 66 件、7.0 回でした。どの依頼も 1 回だけの実行なので、1、2 件の差は誤差です: [ベンチマークのページ](docs/benchmark.md) |

```bash
python3 tests/corpus.py --fetch --verify     # 約 1.4 GB をダウンロードしてから検証（4K では遅い）
python3 tests/bench_sync.py --cases 100
python3 tests/bench_silence.py
python3 tests/bench_scenes.py
```

ベンチマークは `tests/bench_*.py`、エージェントの評価は [evals/](evals/)、回ごとの結果は `evals/results/` にあります。同じ依頼をスキルありとなしで、モデルとリリースごとに比べた結果は [ベンチマークのページ](docs/benchmark.md) にあり、`benchmarks/results/` から作ります（`python3 benchmarks/run.py MODEL --arm skill|raw`）。

<a id="captions-on-a-phone-capture-and-a-2997-control"></a>

### スマートフォンの素材と 29.97 fps の比較用クリップでの字幕

`tests/caption_delivery.py` は、始まり近く、中ほど、終わり近くに 3 つの字幕を置いたクリップで `cut.py --accurate`、`caption.py --mode mux`、`export.py --preset copy` を動かし、納品した字幕を 1 つずつ、指定した時刻と比べます。確かめるのは次の 3 つです。開始のずれが 1 フレーム以内か。画面に初めて出るまでの遅れが 1 フレーム未満か。終わりが、`--min-duration` で決まる時刻と合うか。素材の情報と ffprobe のパケットの時刻、各段階のサンプルレート、カットが選んだ固定のフレームレート、納品の長さも記録します。毎回、30000/1001 の CFR のクリップを自分で作り、比較用に同じ確認をします。[その報告](docs/caption-delivery/cfr-30000-1001-control.md)（600 秒、FFmpeg 6.1.1）は合格で、最後の 0.4 秒の字幕は、既定の最短の長さに合わせて 1 秒に延びています。このリポジトリに、スマートフォンの映像は入っていません。自分の素材を確かめるには、ファイルを置いたまま次を実行します。

```bash
python3 tests/caption_delivery.py ~/Movies/IMG_0001.MOV --report-dir ~/caption-report
# または: FFMPEG_SKILL_PHONE_CAPTURE=~/Movies/IMG_0001.MOV python3 tests/caption_delivery.py --report-dir ~/caption-report
```

素材は読むだけです。カットしたもの、字幕を付けたもの、納品したものは一時フォルダに置き、あとで消します（`--work DIR` なら残します）。確認が 1 つでも失敗すれば、終了コードは 1 です。報告には、ファイルの名前と、メーカー、機種、ソフトウェアのタグが入ります（撮影場所は入りません）。人に渡す前に読んでください。スマートフォンで撮った実際の VFR の素材は、ここではまだ動かしていません。

<a id="a-one-hour-recording"></a>

### 1 時間の収録

2.17.0（2026-10-25）で、60 分の 1080p30 の H.264 のファイル 1 本（4.3 GB、AAC モノラル 48 kHz、映像は合成した `testsrc2`、音声はトーン）を使って測りました。マシンは 2.1 GHz の 4 vCPU の Xeon、FFmpeg 6.1.1、Linux で、ツールは 1 つずつ動かしました。分析の行は、1 時間全体を読みます（`silence.py`、`scenes.py`、`check.py` は 3600 秒と報告します）。編集と書き出しの行は、そこからストリームコピーで切り出した 10 分の区間を使いました。最後の行は、1 時間全体です。

| 手順 | 実時間 | 注記 |
|---|---|---|
| `probe.py` | 0.3 秒 | |
| `silence.py --list` | 14 秒 | 音声のデコード 1 回 |
| `loudness.py --measure-only` | 66 秒 | |
| `look.py`（コンタクトシート） | 97 秒 | |
| `scenes.py` | 241 秒 | |
| `check.py --platform youtube --content` | 308 秒 | `dropouts` も含め、どの行も 1 時間全体が対象です |
| `cut.py`、10 分のストリームコピーの区間 | 2.4–4.4 秒 | 再エンコードなし |
| `join.py`、10 分の区間 2 つ | 624 秒 | `join.py` は、クロスフェードを入れ、サイズなどをそろえるために、既定で再エンコードします（そろっているクリップなら `--copy` で避けられます） |
| `export.py --preset youtube`、10 分の区間 | 514 秒 | 既定の `medium` のプリセットで実時間のおよそ 1.2 倍 |
| `export.py --preset youtube --fast`、同じ区間 | 162 秒 | `veryfast` で実時間のおよそ 3.7 倍 |
| `export.py --preset youtube`、1 時間全体 | 1802 秒で強制終了 | 既定の 1800 秒の `--timeout` で `kind: timeout`（下記） |

**1 時間全体の再エンコードは、既定の `--timeout` に収まりません。** 上限は ffmpeg の呼び出し 1 回あたり 1800 秒です。このマシンでは、1 時間全体の `export.py --preset youtube` が 1802 秒で止まり（`kind: timeout`、終了コード 124）、何も書かれませんでした。10 分の区間と同じ速さなら、約 50 分かかる計算です。1 時間全体の `join.py` も、上限ぎりぎりになります。直し方はエラーメッセージに出ます。長いマスターには `--timeout 0`（上限なし）かもっと大きな値、または `--fast` を付けてください。`--fast` なら、測った速さで 1 時間がおよそ 16 分です。分析のツールとストリームコピーのカットは、上限よりずっと短く終わります。

<a id="plan-a-long-edit-or-batch"></a>

### 長い編集や一括処理を計画する

1. マスターを調べ、確認用の軽いコピーを 1 つ作ります。
   `python3 scripts/proxy.py master.mp4 --width 640 -o review.mp4`
   最終のカットにはマスターを使い、選んだ位置はマスターの時刻で確かめます。
2. ファイル全体の分析は一度だけ行い、結果を保存します。たとえば
   `python3 scripts/silence.py master.mp4 --list --json > silence.json` は、
   確認する区間を並べます。使う区間を `cut.py --segments` に渡します。素材の一部しか納品しないなら、縦横比の変更、字幕、効果の前に切っておきます。
3. 代表的な区間を、納品するときの解像度、コーデック、品質で書き出し、かかった時間から `--timeout` を決めます。ツールとその FFmpeg の子プロセスを合わせた、メモリーの使用量の最大値も見てください。一括処理は `--jobs 1` から始めます。同じサンプルで速くなり、メモリーにも余裕があるときだけ、`--jobs 2` に上げます。同時に動くエンコードは、それぞれがデコーダー、フィルターのバッファー、エンコーダーのスレッドを使います。並列の一括処理では、全体で 1 つのタイムアウトです。

<a id="install"></a>

## インストール

インストールの方法は次のとおりです。それぞれの手順は表の下にあります。

| 方法 | 対象 | コマンドかリンク |
|---|---|---|
| npm | Claude Code、Cursor、Codex のスキルのフォルダ | `npx ffmpeg-skill`（[npmjs.com/package/ffmpeg-skill](https://www.npmjs.com/package/ffmpeg-skill)） |
| Claude Code のプラグイン | Claude Code 2.1.275 以降（2.1.69 から 2.1.274 は下の 2 つのコマンド） | `/plugin install ffmpeg-skill --marketplace kajisho5/ffmpeg-skill` |
| Codex のプラグイン | Codex CLI | `codex plugin marketplace add kajisho5/ffmpeg-skill --sparse .claude-plugin`、続けて `codex plugin add ffmpeg-skill@ffmpeg-skill` |
| Gemini CLI の拡張機能 | Gemini CLI | `gemini extensions install https://github.com/kajisho5/ffmpeg-skill` |
| MCP サーバー | シェルの無いクライアント | `npx -y ffmpeg-skill mcp`（[MCP](#mcp) を参照） |
| MCP Registry | レジストリから入れるクライアント | `io.github.kajisho5/ffmpeg-skill`（[項目](https://registry.modelcontextprotocol.io/v0/servers/io.github.kajisho5%2Fffmpeg-skill/versions/latest)）。新しいバージョンは、npm のあとにリリースのワークフローが登録します。登録に失敗すると、項目は前のバージョンのままになります |
| GitHub のリリース | バージョンを固定して使う人 | [リリース](https://github.com/kajisho5/ffmpeg-skill/releases) |

プラグインを紹介するディレクトリには、まだどこにも載っていません。Claude のプラグインのディレクトリは、スクリプトやプログラムを含むプラグインを、Anthropic が Verified と認めた組織からしか受け付けません。その認定を申し込む方法がまだ無いので、申請は保留しています（ツールは Python のファイルなので、テキストだけの版では動くものが何も入りません）。Cursor Marketplace、Gemini CLI の拡張機能のギャラリー、Glama には申請済みで、審査か取り込みを待っています。載ったら、この表に行を足します。それまでは、上の方法がすべてです。

```bash
npx ffmpeg-skill              # Claude Code   → ~/.claude/skills/ffmpeg-skill
npx ffmpeg-skill --cursor     # Cursor        → ~/.cursor/skills/ffmpeg-skill
npx ffmpeg-skill --codex      # Codex         → ~/.agents/skills/ffmpeg-skill（Cursor もこの場所を読みます）
npx ffmpeg-skill --all        # 3 つすべて
npx ffmpeg-skill setup        # このマシンで見つかったすべてのエージェントに。FFmpeg が無ければそれも入れ、最後に doctor
npx ffmpeg-skill --project    # このプロジェクトに → ./.claude/skills/ffmpeg-skill
npx ffmpeg-skill --dir ./my-skills
npx ffmpeg-skill --uninstall  # 選んだ先から取り除く（--codex は古い ~/.codex/skills の場所も片付けます）
```

Claude Code のプラグインとして入れる場合（Node は不要で、更新は `claude plugin update`）。このリポジトリが、プラグインのマーケットプレイスを兼ねています。

```bash
/plugin install ffmpeg-skill --marketplace kajisho5/ffmpeg-skill      # Claude Code 2.1.275 以降で
claude plugin marketplace add kajisho5/ffmpeg-skill --sparse .claude-plugin   # 2.1.69 から 2.1.274: マーケットプレイスを追加し、
claude plugin install ffmpeg-skill@ffmpeg-skill                               # そこから入れる
```

ほかに 2 つのホストでも、同じリポジトリをプラグインとして入れられます（Codex CLI 0.167 と Gemini CLI 0.68 で確認）。

```bash
codex plugin marketplace add kajisho5/ffmpeg-skill --sparse .claude-plugin   # Codex: マーケットプレイスを追加し、
codex plugin add ffmpeg-skill@ffmpeg-skill                                   # 続けてプラグインを入れる
gemini extensions install https://github.com/kajisho5/ffmpeg-skill   # Gemini CLI（リポジトリ全体を複製します。下を参照）
```

[`.agents/plugins/marketplace.json`](.agents/plugins/marketplace.json) は、特定のエージェントに限らないマーケットプレイスです。Claude のマーケットプレイスと同じく、リリースが作る `plugin` ブランチのディレクトリを指します。Codex では、`.claude-plugin` の sparse checkout なしで追加できます（Codex CLI 0.171.0 で確認）。

```bash
codex plugin marketplace add kajisho5/ffmpeg-skill
codex plugin add ffmpeg-skill@ffmpeg-skill
```

これらのホストが読むプラグインのスキルは、`skills/ffmpeg-skill/SKILL.md` だけです。このファイルは、ルートの `SKILL.md` から作ったコピーです（`.github/scripts/build_plugin_skill.py`。古くなるとテストが失敗します）。Cursor のプラグインのマニフェスト（`.cursor-plugin/plugin.json`）は、Cursor Marketplace のために置いてあります。Cursor の説明に従っていますが、まだ審査を通っていません。Codex のマニフェストは [`.codex-plugin/plugin.json`](.codex-plugin/plugin.json) です。

プラグインは、丸ごとインストールしてください。このスキルのファイルは、`scripts/`、`references/`、`templates/` を 2 つ上のディレクトリ（`../../scripts/`）に探します。`skills/ffmpeg-skill/SKILL.md` だけをコピーしたり、フォルダの構成を平らにしたりするスキルマネージャーでは、パスが合わず、ツールが動きません。`scripts/` が無いとき、エージェントは、ファイルの隣とプラグインのキャッシュで `scripts/` を探します。見つからなければ止まり、プラグインを丸ごと入れ直すように頼みます。スキルのディレクトリを 1 つだけコピーするマネージャーでは、`npx ffmpeg-skill` を使ってください。`SKILL.md` の隣に `scripts/` が入ります。

プラグインで入れたスキルの名前は `ffmpeg-skill:ffmpeg-skill` になります。マニフェストは 2 種類です。[.claude-plugin/plugin.json](.claude-plugin/plugin.json) のバージョンは、リリースのたびに自動で更新されます。[.claude-plugin/marketplace.json](.claude-plugin/marketplace.json)（と、内容をそろえた [`.agents/plugins/marketplace.json`](.agents/plugins/marketplace.json)）は、`plugin` ブランチの `ffmpeg-skill/` ディレクトリを指します。そこに入っているのは、スキルが動くときに読むファイルだけ（約 4 MB）で、リリースのたびに作り直します。リポジトリ全体は、その 10 倍を超えます。`--sparse .claude-plugin` を付けると、Claude のマーケットプレイスのチェックアウトも小さくなります（3.4.0 で測ると、Claude Code 2.1.322 で 50 MB が 1.1 MB に、Codex 0.167 で 66 MB が 2.2 MB になりました）。付けなくても、入るものは同じです。`git-subdir` の取得元には、Claude Code 2.1.69 以降が必要です（Ubuntu 22.04 のように git が 2.39 より古いところでは 2.1.288 以降。Claude Code の変更履歴によるもので、ここでは動かしていません）。それより古ければ、Claude Code を更新するか、`npx ffmpeg-skill` を使ってください。

Gemini CLI だけは、大きさが違います。`gemini extensions install` にリポジトリの URL を渡すと、既定のブランチを複製します。`plugin` ブランチではなく、テスト、評価、デモのギャラリーも含むリポジトリ全体が入ります。それでも動きます。スキルに必要なもの以外までコピーするのは、ここに挙げた方法の中でこれだけです。

Node なしで入れる場合: このリポジトリを複製し、`SKILL.md`、`package.json`、`LICENSE`、`scripts/`、`templates/`、`mcp/`、`references/` と、`docs/` からは `docs/contract.md` の 1 ファイルだけを、エージェントのスキルのディレクトリにコピーします。`npx ffmpeg-skill` が入れるものとほぼ同じです（違いは、パッケージに入れていないメンテナー用の記録 `references/process-pitfalls.md` だけです）。`docs/` の残りはコピーしないでください。約 14 MB のデモの GIF で、どのツールも読みません。`templates/` が無いと `--template` はどれも書き出せず、`package.json` が無いと、契約のバージョンが unknown になります。

入れたあとに:

```bash
npx ffmpeg-skill doctor           # 必要な FFmpeg の部品はすべてあるか
npx ffmpeg-skill contract --json  # エージェントのフレームワークから見える内容
```

FFmpeg 本体:

| OS | コマンド |
|----|---------|
| macOS | `brew install ffmpeg-full` のあと、`PATH` に通します（下記）。標準の `ffmpeg` のフォーミュラには、subtitles、drawtext、zscale のフィルターがありません |
| Ubuntu / Debian | `sudo apt install ffmpeg` |
| Windows | `winget install Gyan.FFmpeg` |

**macOS の `ffmpeg-full` は keg-only です。** Homebrew は入れるだけで、リンクはしません。`brew install ffmpeg-full` のあとも、`PATH` の `ffmpeg` は、機能の少ない標準のフォーミュラのまま（ほかのフォーミュラと一緒に入っていることがよくあります）か、無いままです。**`PATH` の `ffmpeg` が Homebrew の標準のフォーミュラなら、スキルは、同じ Homebrew の場所にある `ffmpeg-full` を自動で使います**（`ffmpeg` も `ffprobe` も `opt/ffmpeg-full/bin` から。`doctor` に表示され、`doctor --json` では `ffmpeg_path` / `ffmpeg_source` でわかります）。`PATH` の `ffmpeg` がそれ以外（tap のビルド、MacPorts、ダウンロードした静的ビルド）なら、そのまま使います。`PATH` に `ffmpeg` がまったく無いときや、シェル全体で使いたいときは、次のどちらかをします。

- **`PATH` の先頭に置く。** シェルのプロファイルに `export PATH="$(brew --prefix ffmpeg-full)/bin:$PATH"` を足します。`brew --prefix ffmpeg-full` は、いつも同じ `opt/` のパスなので、更新しても使えます。ただし、プロファイルを読んだシェルから起動したプログラムにしか効きません。
- **標準のフォーミュラの上にリンクする:** `brew unlink ffmpeg 2>/dev/null; brew link --overwrite --force ffmpeg-full`。どのプログラムからも使えますが、`brew doctor` は、keg-only のフォーミュラをリンクしたことを警告します。標準の `ffmpeg` を更新したときに、何の知らせもなく、そちらのリンクに戻ったこともあります。更新のあとは、`command -v ffmpeg` がまだ `ffmpeg-full` の中を指すかを確かめ、違っていればリンクし直してください。

<a id="updating"></a>

### 更新

リリースは、週に何度も出ることがあります。入れたときと同じ方法で更新してください。

```bash
grep '"version"' ~/.claude/skills/ffmpeg-skill/package.json   # 入っているバージョン（Cursor: ~/.cursor/skills、Codex: ~/.agents/skills）
npm view ffmpeg-skill version                                  # 最新のリリース
npx ffmpeg-skill@latest setup                                   # 見つかったエージェントすべてに入れる（あれば更新する）。FFmpeg が無ければ、システムのパッケージマネージャーを動かすことがある
npx ffmpeg-skill@latest setup --preview                         # インストール先と FFmpeg の処理を表示。インストールも doctor も実行しない
npx ffmpeg-skill@latest setup --no-ffmpeg                       # パッケージマネージャーを使わずに入れる。doctor は動く（FFmpeg が無ければ終了コードは 0 以外）
npx ffmpeg-skill@latest --cursor                                # setup なしでエージェント 1 つ（--claude、--codex も）。doctor は飛ばす
npx ffmpeg-skill@latest --project                               # 同じプロジェクトのディレクトリから実行する
npx ffmpeg-skill@latest --dir ./my-skills                        # 前と同じ親ディレクトリを使う
```

管理対象のマシンでは、先に `setup --preview` でスキルのインストール先と
パッケージマネージャーの処理を確認できます。`ffmpeg -version` が動くかを確認するだけで、
スキルのファイルは書き込まず、パッケージマネージャーや `doctor` も実行しません。
パッケージマネージャーを使わない場合の確認には `--no-ffmpeg` も指定します。
`npx` 自体はプレビューが始まる前に npm パッケージを取得する場合があります。
入手済みのパッケージをオフラインで確認するには
`node /path/to/ffmpeg-skill/bin/install.js setup --preview` を実行します。
確認と承認が済んだら、`--preview` を外してインストールします。

プラグインと拡張機能で入れた場合:

| ホスト | 更新 | アンインストール |
|---|---|---|
| Claude Code | `claude plugin marketplace update ffmpeg-skill` のあと `claude plugin update ffmpeg-skill@ffmpeg-skill` を実行します。反映には Claude Code を再起動します。 | `claude plugin uninstall ffmpeg-skill@ffmpeg-skill` を実行します。 |
| Codex CLI | 0.167.0 では `codex plugin marketplace upgrade ffmpeg-skill` を実行します。マーケットプレイスに新しい版があれば、Codex は、入っているプラグインのキャッシュも更新しようとします。 | `codex plugin remove ffmpeg-skill@ffmpeg-skill` を実行します。 |
| Gemini CLI | `gemini extensions update ffmpeg-skill` を実行すると、取得元の変更を取り込みます。 | `gemini extensions uninstall ffmpeg-skill` を実行します。どちらの変更のあとも Gemini CLI のセッションを再起動します。 |

Claude Code で、プロジェクトかローカルに入れたときは、`claude plugin update` と `claude plugin uninstall` の両方に、同じ範囲の `--scope project` か `--scope local` を付けます。Claude Code 2.1.281 より前の `plugin update` は、付けないとユーザーの範囲を更新します。

Codex CLI 0.167.0 で、マーケットプレイスは最新なのにプラグインが古いままのときは、リリースが `plugin` ブランチに届いたあとで、`codex plugin add ffmpeg-skill@ffmpeg-skill` をもう一度実行します。アンインストールしなくてもキャッシュが新しくなり、Codex のユーザーの設定でプラグインが有効になります。

手でコピーした場合（上の「Node なしで入れる場合」）は、新しい版を複製するかダウンロードし、同じファイルをもう一度コピーして置き換えます。

バージョンを動かしたくないときは、`npx ffmpeg-skill@4.1.3` のように番号を付けると、そのバージョンが入ります。バージョンの間で何が変わったかは [CHANGELOG.md](CHANGELOG.md) にあります（リリースごとに短い節が 1 つ）。4.x の中では、更新しても 12 個の安定版のツールの呼び出しは壊れません（[安定性](#stability) を参照）。

<a id="troubleshooting-an-installed-copy"></a>

### インストールしたコピーを調べる

確認は、スキルを動かしている環境で行います。別のシェルで試すだけでは足りません。最初のコマンドは、インストールしたコピーの `scripts/` があるディレクトリから実行します。`npx ffmpeg-skill`、Claude Code のプラグイン、手でコピーしたものではスキルそのもののディレクトリ、Codex のプラグインではプラグインのいちばん上のディレクトリ（`skills/` があるところ）です。

```bash
python3 scripts/_contract.py doctor --json  # scripts/ があるディレクトリから
npx ffmpeg-skill doctor --json              # 呼び出した npm パッケージの点検。プラグインのコピーではない
```

- **ターミナルでは動くのに、エージェントでは動かない。** `ffmpeg_path` と `ffprobe_path` を、エージェントが使っているファイルと比べます（3.13.0 より古いコピーは、これを報告しません。先に更新してください。[更新](#updating) を参照）。2 つとも、同じビルドのものを使います。ホストに渡す PATH を変えたら、ホストを再起動します。Python を直接呼ぶコマンドが失敗するなら、`python3 --version`（3.10 以上）を確かめます。Windows で `python3` が無ければ、`python` か `py -3` を使います。
- **あるツールだけ動かない。** インストールしたコピーの報告にある `tools`（たとえば `tools.stabilize`）で、そのツールの `usable` と、あれば `fix` を見ます。全体の結果の読み方は [クイックスタート](#quick-start) にあります。
- **エージェントが、まだ古いバージョンを使う。** 報告にある、インストールしたコピーの `version` を見て、入れた方法に合わせて [更新](#updating) します。npm のコマンドが新しいバージョンを表示しても、エージェントのコピーが更新されたとは限りません。

<a id="requirements"></a>

## 動作環境

- FFmpeg 6.1 以上（古いビルドはエラーになります）。どれかのツールが必ず使うもの（`doctor` が `ok` になるには、すべて必要）: `libx264`、`aac`、フィルターの `drawtext`、`subtitles`（libass）、`loudnorm`、`xfade`、`acrossfade`、`amix`、`overlay`、`scdet`、`silencedetect`、`cropdetect`、`tile`、`tpad`、`boxblur`、`hqdn3d`、`yadif`、`reverse`、`rotate`、`showwaves`、`v360`、`xstack`、`vidstabdetect`/`vidstabtransform`（libvidstab、`stabilize.py` だけ）。`doctor --json` はこれらを `capabilities.required` に並べます。特定のフラグでだけ必要なもの: `libx265`、`prores_ks`、`libzimg` / `zscale`、`libmp3lame`、`libopus`、`libvorbis`、`ass` フィルター。どれがあるかは `doctor` でわかります。apt と gyan.dev のビルドには、すべて入っています。Homebrew のビルドには、`libass` / `libfreetype` / `libzimg` の無いものがあり、`doctor` が `missing` と報告します。
- Python 3.10 以上、標準ライブラリだけ
  - Python 3.10 は 4.38.0 から非推奨です。5.0.0 では 3.11 以上が必要になります（#838）
- GPU、VRAM、ローカルの LLM は要りません。ffmpeg-skill に言語モデルは入っていません。FFmpeg は、既定では CPU で動かします。映像のエンコードで GPU を使うのは、`--hw`、`FFMPEG_SKILL_HW=1`、`FFMPEG_SKILL_ENCODE` の `hw=1` のどれかで指定したときだけです。例外は 1 つで、コーデックごとに決まります。Apple Silicon で、ffmpeg のビルドに `libx264`（または `libx265`）が無く、対応する VideoToolbox のエンコーダーがあるときは、H.264（または HEVC）に使える CPU のエンコーダーが無いので、指定しなくても VideoToolbox を使います（`silence.py --profile` / `verify.py --profile` による pacing `.mp4` の納品と検証は対象外で、`libx264`（HDR の素材では `libx265`）を直接使います。`--no-hw` なら CPU を指定できます。[GPU でエンコードしますか？](#does-it-encode-on-the-gpu)）。ツールを呼び出すコーディングエージェント（Claude Code、Cursor、Codex など）は、クラウドのサービスでも、ローカルのモデルでもかまいません。どちらを選んでも、映像の処理は変わりません。文字起こしは、指定したときだけ、手元の音声認識エンジンを使います。一部のエンジン（openai-whisper、whisper.cpp、parakeet-mlx など。faster-whisper は CPU で動きます）は、FFmpeg のエンコードと違い、エンジン自身の既定で CUDA や Metal などの GPU を自動で使うことがあります。
- Node 16 以上（`npx` のインストーラーを使うときだけ）

`doctor` が使う `ffmpeg -filters`/`-encoders`/`-bsfs`/`-version` は、すぐに終わるはずのものです。10 秒で打ち切り、`failed` と報告します。実際の処理（カット、リサイズ、字幕など）の `ffmpeg` の上限は `--timeout` です（既定 1800 秒、`FFMPEG_SKILL_TIMEOUT`、`0` = 上限なし）。上限を超えるとプロセスを止め、途中までの出力を消し、`kind: timeout`（終了コード 124）で失敗します。長い `--accurate` の再エンコードでは、上限なしにするより、上限の値を上げてください。`-nostdin` を必ず付けるので、ffmpeg が stdin の入力を待って止まることはありません。

<a id="stability"></a>

## 安定性

4.x では、約束の内容がツールによって違います。コアの 12 個（`contract --json` で `stability: stable`）は、ツールの名前、CLI の引数、JSON の出力のキー、終了コードを 5.0 まで変えません。残りの 29 個（`beta`）では、マイナーリリースで引数や出力のキーを消したり、名前を変えたりすることがあります。その場合は、1 つ前のマイナーから `deprecated` で予告します。この 2 語が表すのはそれだけで、動作の良し悪しではありません。`beta` のツールも、`stable` のツールと同じテストを同じ CI で受け、書き出したものを同じように測ります。`beta` だからといって避ける理由はありません。すべてのツールの引数の名前はテストで固定してあるので、互換性を壊す変更は、パッチに入る前に CI で止まります。約束すること、しないこと、廃止の手順は [docs/contract.md](docs/contract.md#stability-guarantee-4x) に、4.0 で変わったことは [What 4.0 changed](docs/contract.md#what-40-changed) にあります。`main` ではなく、タグの付いたバージョンに固定して使ってください。

<a id="docs"></a>

## ドキュメント

| | |
|---|---|
| [docs/use-cases/](docs/use-cases/README.md) | 6 つの依頼を最初から最後まで: 何と頼むか、コマンド、結果、確かめること（英語） |
| [README.md](README.md) | この README の英語版（開発者向けの「Development」の節を含む） |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 範囲、開発環境、テスト、プルリクエストに求めること |
| [docs/roadmap.md](docs/roadmap.md) | 4.x のあとに残っていることと、5.0 で変えるかもしれないこと。これまでの変更は CHANGELOG.md にあります |
| [docs/design-decisions.md](docs/design-decisions.md) | 不具合に見えて、実は意図した動作の一覧。理由と、それを固定するテストもあります。不具合を報告する前に読んでください。4.26.5 より後のものは [docs/design-decisions.d/](docs/design-decisions.d/) に 1 件 1 ファイルで置きます |
| [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) | Contributor Covenant 2.1。連絡先は SECURITY.md の窓口です |
| [SECURITY.md](SECURITY.md) | 問題を非公開で報告する方法 |
| [SKILL.md](SKILL.md) | エージェントが読むファイル: 手順、依頼 → ツールの対応、音声だけのときの決まり、報告の形、落とし穴 |
| [references/scripts.md](references/scripts.md) | 全ツールのフラグごとの説明 |
| [references/scripts.md § Verdict thresholds](references/scripts.md#verdict-thresholds-what-passes) | `verified` と `check.py` の判定に使うすべての数値（許容範囲、無音のレベル、プラットフォームごとのラウドネスと長さ）と、それを決めている定数やフラグ |
| [references/devices.md](references/devices.md) | 実機についての記録（iPhone の HDR、GoPro、DJI、画面録画） |
| [references/ci-platform-pitfalls.md](references/ci-platform-pitfalls.md) | OS ごとの ffmpeg/CI の動きの違いで、すでに調べたもの。Windows/macOS だけで落ちるテストを調べ直す前に読んでください |
| [references/process-pitfalls.md](references/process-pitfalls.md) | 作業の進め方で一度した間違いの記録（機能の一覧を狭めて固定したテストを壊した、この環境でできない git/GitHub の操作をやり直した、本物のプラットフォームの違いと気づかずに試験データを作り直した）。同じ間違いをしたら書き足します |
| [docs/contract.md](docs/contract.md) | 契約の各フィールドの説明、MCP との関係、計画を立てる側での使い方 |
| [examples/README.md](examples/README.md) | ふつうの言葉での依頼と、そのとき動くコマンド、`brand.json`、`project.json`、一括処理のレシピ |
| [tests/fixtures/README.md](tests/fixtures/README.md) | テストに使う FFmpeg の一覧。どれが実際の出力で、どれが手で作ったものか |
| [CHANGELOG.md](CHANGELOG.md) | リリースごとの変更 |

<a id="support"></a>

## 支援

このスキルが役に立ったら、[GitHub Sponsors](https://github.com/sponsors/kajisho5) で開発を支援していただけます。issue やプルリクエストも歓迎します。

<a id="license"></a>

## ライセンス

[MIT](LICENSE)

ffmpeg-skill は、お使いの FFmpeg のビルドを別の実行ファイルとして動かします。FFmpeg には FFmpeg のライセンスがあります。
LGPL のビルドにも、SVT-AV1 や VideoToolbox のようなエンコーダーが入っていることがあります。
libx264、libx265、libvidstab のような GPL の部品を含むビルドは、GPL の条件に従います。既定の x264/x265 でのエンコードと、`stabilize.py` が使う vid.stab のフィルターが、これに当たります。
`--enable-nonfree` で作ったビルドは、FFmpeg が再配布できないものとしています。使っているビルドのライセンスは `doctor` に表示されます。
くわしくは [FFmpeg のライセンスと配布についての情報](https://ffmpeg.org/legal.html) にあります。
