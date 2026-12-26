# Showcase

Three large models. ParCAD photographs each in about a minute, and measuring one takes
longer than its usual 20 seconds, so they are kept out of `examples/`, which every new
install copies. Measure one from a shell:

```bash
parcad showcase/armillary-sphere.js --timeout 600
```

The sphere takes about half a minute and the F-1 about two. The J-5 takes
about three and a half in the app or over MCP, with `timeout_s: 600`. This command does not
finish it in ten, because it measures the clearance of every pair of its 146 bodies, and the
app only of those that could matter.

| file | part |
|---|---|
| `f1-engine.js` | the Rocketdyne F-1 of the Saturn V at 1:25, from its technical manual |
| `wright-j5.js` | the Wright J-5 "Whirlwind" of the Spirit of St. Louis at 1:5.7, from NACA reports and a 1929 textbook; `CRANK_DEGREES` turns the crank and `OPEN_FRONT` opens the case |
| `armillary-sphere.js` | the sky as brass rings about the earth, on a stand; six checks hold every body to the one that carries it |

Each script says what it took from a source, what it traced and what its author made up.
They are display models, not parts to print as drawn.
