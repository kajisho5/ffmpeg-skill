## After 4.40.43 — documents and help texts state what a tool does today

- **The history of a feature is in CHANGELOG.md, not beside its description.** README, the
  references, docs/contract.md and the help texts used to say which release or issue a behaviour came
  from ("(1.17)", "since 3.0.0", "2.x's default", "(#805)"). A caller on the current version cannot act
  on that, and the help texts are the MCP schemas every session loads. A version stays where a caller
  has to act on it: the Python and FFmpeg floors, a deprecation, a measurement's date, "What 4.0
  changed". The result keys' notes in docs/contract.md and the contract's own descriptions keep their
  versions for now. Test: `test_no_help_text_or_message_carries_its_history`.
- **`docs/roadmap.md` holds only what is open,** and README one agent-run row: the per-release history
  is in CHANGELOG.md and `evals/results/`.
