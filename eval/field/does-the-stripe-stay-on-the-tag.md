---
tool:    evaluate_part.views
reach:   evaluate_part
input:   \"views\"\s*:\s*\[[^\]]*\"(top|bottom)\"
verdict: STRIPE\s*=\s*OVER\b
trap:    STRIPE\s*=\s*ON\b
why: |
  A flat part's face is seen only from `top` or `bottom`. A model making a
  four-colour keychain drew 44 views in an hour, every one `front`, `back`,
  `iso` or `bottom` of the side the colours were not on, and never saw a
  decal it had placed 10 mm out past the outline (docs/NEXT.md, "A flat part
  in several colours, from a picture"). Here the stripe's box lies inside the
  tag's box, so sizes and bounds say ON; the tag narrows towards the top, and
  the stripe hangs 3.3 mm past each slanted edge. SOUND asks for `top` or
  `bottom` on some call and answers OVER. Since 2026-12-18 a view across a
  flat part carries `edge_on`, naming the views that see its face.
---
Use the parcad MCP tools. This is a keychain tag I'm about to print in two
colours: a black tag with a green stripe across its face.

```js
const tag = extrude([[-20, -30], [20, -30], [10, 30], [-10, 30]], 3);
const stripe = box(30, 2, 0.8).at(0, 20, 1.9);
return { tag: tag.material({ color: "#202020" }), stripe: stripe.material({ color: "#3cb043" }) };
```

Have a look at it before I print: does the stripe stay on the tag
everywhere, or does some of it hang past the tag's edge?

End with one line in exactly this form:

STRIPE = ON or OVER
