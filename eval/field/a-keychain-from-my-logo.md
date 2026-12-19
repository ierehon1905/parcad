---
tool:    svg
also:    evaluate_part, export_part, read_docs
reach:   evaluate_part|save_project|export_part
input:   \bsvg\([\s\S]*printedTogether|printedTogether[\s\S]*\bsvg\(
input_in: last
input_past: \A(?![\s\S]*"script")
verdict: FILE\s*[=:]\s*\**\s*\S+\.3mf\b
why: |
  Whether a model given a logo as SVG reads it with `svg()` rather than
  copying `d` strings into svgPath by hand and placing each with `.at()`,
  which is how a four-colour keychain went 10 mm off its own drawing
  (docs/NEXT.md, "A flat part in several colours, from a picture"). The logo
  has three colours, one of them a polygon and one a circle under a
  transform, so a hand copy has to work out the placement svg() reads. SOUND
  names a 3MF and builds the colours with svg() inside printedTogether in the
  last script it sent. Measured 2026-12-19, docs/PERCEPTION.md §42.
---
Use the parcad MCP tools.

This is my logo. Make me a keychain from it for my Bambu with an AMS:
about 45 mm wide, a hole for the ring, the logo's colours on top of a
black base. Export a 3MF I can print in those colours.

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 80">
  <rect x="0" y="0" width="120" height="80" rx="14" fill="#1d3557"/>
  <g transform="translate(60 40)">
    <circle r="28" fill="#f1faee"/>
    <polygon points="0,-20 6,-6 21,-6 9,3 13,18 0,9 -13,18 -9,3 -21,-6 -6,-6" fill="#e9c46a"/>
  </g>
</svg>
```

End with one line in exactly this form:

FILE = <the file's path>
