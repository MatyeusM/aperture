# Rajdhani

- Source: https://github.com/google/fonts/tree/main/ofl/rajdhani
- Designer: Indian Type Foundry
- License: SIL Open Font License 1.1 (see `OFL.txt`)
- Vendored weights: Regular, Medium, SemiBold, Bold
- Subsetted in place with fontTools (`pyftsubset`) to Latin, Latin-1,
  Latin Extended-A/B, general punctuation, currency, arrows, and math
  ranges (~65 KiB per weight instead of ~380 KiB). Glyphs outside these
  ranges (e.g. Cyrillic, CJK, `²`, `→` — the latter two were already
  absent upstream) fall back to system fonts via Qt.
