# しくみ

```mermaid
flowchart TD
    U[利用者の依頼] --> A[AI エージェント<br/>Claude Code · Cursor · Codex]
    A -->|読む| S[SKILL.md<br/>手順、依頼 → ツールの対応、報告の形]
    A -->|実行| T[構造化されたツール<br/>scripts/&lt;name&gt;.py、型のある argparse のフラグ]
    T --> C[契約<br/>入力スキーマ · 役割 · 必要な機能 · 検証の方針]
    C --> D[機能の検出<br/>doctor: available / missing / unknown]
    D --> F[FFmpeg の実行<br/>シェルなし、できればストリームコピー]
    F --> V[検証<br/>probe · check · look.py のコンタクトシート]
    V --> R[構造化された結果<br/>--json: status, output, commands, probe]
    R --> A
```

MCP では、同じツールに、自分ではツールの表を持たない通信路を通して届きます。

```mermaid
flowchart LR
    M[MCP クライアント<br/>Claude Desktop · Cursor · どのクライアントでも] --> P[mcp/server.py<br/>stdio JSON-RPC]
    P -->|tools/list| C[契約から作る ToolSpec<br/>名前 · 順番 · inputSchema]
    P -->|tools/call| T[scripts/&lt;name&gt;.py]
    C -.作られる元.-> K[scripts/_contract.py]
    T -.記述される.-> K
```

`tools/list` の名前、順番、`inputSchema` は、起動時に各ツールの argparse のパーサーから変換されます。新しいフラグや新しいスクリプトは `mcp/` を編集しなくても MCP に現れます。テストがスキルをコピーし、スクリプトを足し、消し、書き換えてから `tools/list` を読み直して、それを確かめています。
