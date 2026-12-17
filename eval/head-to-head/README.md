# Head to head, October 2026

Six requests, four tools, three models, four tries each: 288 parts, every one
graded by `grade.py` on stock OpenCASCADE 7.9, which no tool in the run
controls. The results and their limits are on
<https://parcad.dev/ai-cad-benchmark/>.

| file | what |
|---|---|
| `requests.md` | what the models were asked for, word for word |
| `grade.py` | the grader: validity, solids, exact volume, size, the gap between bodies, and point probes for holes, rounds and the notch |
| `Dockerfile` | the environment it ran in |

ParCAD's authors wrote the requests and ran it. Two of the six, the beads and
the retainer, are cases ParCAD patches OpenCASCADE for, and the boss rewards a
refusal ParCAD has.

```bash
docker build -t h2h-grade eval/head-to-head
python grade.py plate plate.step        # inside it
```
