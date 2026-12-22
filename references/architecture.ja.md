# しくみ

```mermaid
flowchart TD
    U[利用者の依頼] --> A[AI エージェント<br/>Claude Code · Cursor · Codex]
    A -->|読む| S[SKILL.md<br/>手順、依頼 → ツールの対応、報告の形]
    A -->|実行| T[構造化されたツール<br/>scripts/&lt;name&gt;.py、引数は argparse で決めたフラグ]
    T --> C[契約<br/>入力スキーマ · 役割 · 必要な機能 · 検証の方針]
    C --> D[機能の検出<br/>doctor: available / missing / unknown]
    D --> F[FFmpeg の実行<br/>シェルなし、できればストリームコピー]
    F --> V[検証<br/>probe · check · look.py のコンタクトシート]
    V --> R[構造化された結果<br/>--json: status, output, commands, probe]
    R --> A
```

MCP からも同じツールを使います。間に入るサーバーは、独自のツール表を持ちません。

```mermaid
flowchart LR
    M[MCP クライアント<br/>Claude Desktop · Cursor · ほかのクライアント] --> P[mcp/server.py<br/>stdio JSON-RPC]
    P -->|tools/list| C[契約から作る ToolSpec<br/>名前 · 順番 · inputSchema]
    P -->|tools/call| T[scripts/&lt;name&gt;.py]
    C -.ここから作る.-> K[scripts/_contract.py]
    T -.ここに記述.-> K
```

`tools/list` の名前、順番、`inputSchema` は、起動時に各ツールの argparse のパーサーから作ります。フラグやスクリプトを足せば、`mcp/` を編集しなくても MCP に出ます。テストでは、スキルのコピーでスクリプトを追加、削除、変更し、`tools/list` を読み直して確かめています。
