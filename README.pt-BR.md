<!-- short -->
<p align="center">
  <a href="https://kajisho5.github.io/ffmpeg-skill/"><img src="brand/hero.webp" width="960" alt="ffmpeg-skill 5. «Say what should change.» Edição de vídeo para agentes de IA. Um cais à noite e, na pedra molhada, um 5 feito de 120 placas de vidro transparente, uma atrás da outra, como um vídeo é uma pilha de quadros. Um laser verde atravessa todas."></a>
</p>

<h1 align="center">Edição de vídeo para o seu agente de IA</h1>

<p align="center">
  Você diz o que deve mudar. Um comando faz tudo em uma única codificação e confere o arquivo que gerou.<br>
  <sub>Edição básica local com FFmpeg · sem conta ou chave de API</sub>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README.ja.md">日本語</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.ko.md">한국어</a> · <b>Português</b></p>

O `npx` requer Node.js 18 ou superior. O executável independente edita sem Node.js.
**[Isole o ambiente](SECURITY.md#untrusted-uploads) antes de abrir mídia de origem desconhecida**, até para consultar os metadados.
As suas próprias gravações não precisam de isolamento. Na maioria dos sistemas Linux, exceto ao usar a placa de vídeo (`--hw`), o FFmpeg [fica confinado](SECURITY.md#ffmpeg-shut-in) aos arquivos da própria tarefa e sem rede, o que não substitui um ambiente isolado. Consulte a [política de privacidade](PRIVACY.md) antes de usar agentes na nuvem, projetos de renderização ou mecanismos externos.

```bash
npx ffmpeg-skill setup
```

Em [entrevistas com uma câmera](docs/interview.md), confira os cortes a partir das posições e dos turnos de fala ou de um resultado de diarização salvo. Para legendas no tempo dos originais concatenados, use `--caption-clock source`. Veja a [tabela de comandos antigos](docs/legacy-commands.md).

Antes de compartilhar o HTML de `make short --page --json`, confira `page_media.embedded`. A prévia inclui toda a gravação, até as cenas removidas. Se o original passar de 300 segundos ou a prévia falhar, será preciso ter o original para reproduzir o vídeo. O corte final fica em outro arquivo.

Clique no tempo **Source** abaixo da fala para voltar à gravação original. **Copy cut times** copia o início e o fim de cada trecho no original e no clipe. Em **Individual pauses**, restaure apenas as pausas desejadas.

O comando coloca a skill onde os agentes da sua máquina a procuram (Claude Code, Cursor, Codex, Gemini CLI, GitHub Copilot,
OpenCode, Muse Code) e instala o FFmpeg se ele faltar. Depois, é só
pedir ao seu agente:

> Faça um Short do talk.mp4 com o título "Diga o que deve mudar".

O agente faz uma chamada só:

```bash
ffmpeg-skill make short talk.mp4 --title "Diga o que deve mudar"
```

<p><img src="brand/short.png" alt="A imagem gravada junto com o vídeo. Antes: plano aberto, 1280×720, 13,0 s, com a parte mantida em destaque. Depois: dois momentos verticais, 1080×1920, 5,6 s, com a palavra dita em amarelo."></p>

## Três comandos

- **`edit`**: diga o que deve ser diferente, com quantos pedidos quiser.
  `ffmpeg-skill edit talk.mp4 -o out.mp4 --from 0:15 --to 0:25 --frame 9:16 --captions auto --lufs -14`
- **`make short`**: uma fala vira um clipe vertical, sem pausas, com o rosto no quadro e legendas palavra por palavra.
- **`review`**: edite à mão no navegador: risque uma palavra e o vídeo é cortado ali.

Para legendas a partir da fala, e para tirar os "ãh", escolha uma vez quem escuta: o **Whisper small**, que o programa roda sozinho, sem Python
(`npx ffmpeg-skill setup speech`, 250 MB), ou **outro de sua preferência**, como whisper.cpp, faster-whisper ou Parakeet
([uma configuração](docs/listeners.md)). Todo o resto funciona sem isso.

**Letra de música, letra por letra:** `ffmpeg-skill caption song.mp4 --lyrics words.txt --karaoke` acende a letra da música junto com a voz. Rode antes, uma vez, `ffmpeg-skill setup lyrics` (445 MB). Tudo acontece na sua máquina. [Como funciona, em inglês](docs/lyrics.md)

**Nova versão:** `ffmpeg-skill update`, ou peça ao seu agente. O programa e as instruções mudam juntos ou nada muda, `update --rollback` volta à versão anterior e `update --auto on` atualiza sozinho, cerca de uma vez por dia, quando o ffmpeg-skill é usado. Fica desligado até você ligar e nunca acontece em CI nem onde `FFMPEG_SKILL_ROOTS` limita as pastas.

## Por que não deixar o agente escrever o FFmpeg?

Os mesmos 24 pedidos do dia a dia, três vezes de cada jeito, com os arquivos medidos:

| | certos | o agente escreveu | levou |
|---|---|---|---|
| só FFmpeg | 70 de 72 | 20.129 tokens | 3 min 32 s |
| ffmpeg-skill 4.40 | 67 de 72 | 24.666 tokens | 5 min 30 s |
| **ffmpeg-skill 5.0** | **72 de 72** | **6.157 tokens** | **2 min 16 s** |

[Como foi medido](README.md#why-not-let-the-agent-write-ffmpeg-itself)

A documentação completa está em [inglês](README.md). Achou um erro nesta tradução? Correções são bem-vindas.

[MIT](LICENSE)
