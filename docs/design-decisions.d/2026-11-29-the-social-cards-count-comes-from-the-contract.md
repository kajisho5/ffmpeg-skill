## After 4.20.0 — the social card's count comes from the contract

- **The card is drawn, and it records what it says.** `brand/og.png` said "42 local FFmpeg tools ·
  12 stable" as pixels, where no count check reads. `brand/og.py` draws the card with ffmpeg
  (drawtext, geq, overlay; Inter and JetBrains Mono) from the contract's count of tools that are not
  an alias of another and of stable tools, and writes that line into the PNG as a `tEXt` chunk.
  `test_the_social_card_says_the_contracts_tool_count` compares the chunk in both copies and
  README's alt text with the contract, so a change of the count fails until the card is drawn
  again. Pixels are not compared: they depend on the font files and the FFmpeg build.
- **The hand-drawn card stayed until the count changed.** Its pixels were not redrawn; the line it
  showed was recorded in it (`og.write_text`, which leaves the image data as it is). The first change
  of the count, 42 to 41 when crop became an alias of fit (#683), replaced it with the drawn one,
  which follows its layout.
- Code: `brand/og.py`. Tests: `test_the_social_card_says_the_contracts_tool_count`,
  `test_the_social_card_generator_draws_the_line_it_records` (tests/test_contract.py).
