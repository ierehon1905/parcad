# A press fit that cracks its hole (2026-12-12)

What `press_fit` in the verdicts was decided on: the premise as measured, what
has a source and what does not, and why it is a side note and never a door. The
rule a part's author meets is in docs/GOTCHAS.md.

**Landed:** `press_fit` in the verdicts, written beside `form` when nothing
fails; the worker's `BodyFit::press_fit` (`crates/parcad-occt/src/press_fit.rs`)
and the sentence (`crates/parcad-evaluation/src/press_fit.rs`); `brief({
material: { name, strainAtYieldPct | strainAtBreakPct, source },
holesPrintSmallerByMm, fitsTestPrinted })`; `eval/cases/press-fit-rings.json`;
`eval/field/does-the-pin-crack-its-hole.md`. Measured after, same requests,
Haiku 5.5 ×4 and Sonnet 5.5 ×2 on the dowel: 6 of 6 asked the user for the
printer's hole and the filament or offered a coupon (before: 0 of 6), 5 of 6
drew a looser bore (Ø4.9–5.05, before Ø4.8–4.9), none wrote a number into
the brief that the user had not given; the bearing seat, Haiku ×2: no
`press_fit` in any reply.

## The reasoning, as written before it was built

A pin pressed into a printed hole splits the plastic around it, and the usual
fix is a slit in the hole or the pin. Today an interfering pin and plate read
as `depth_mm` (the radial interference) and the wall around the hole as a

- **The stretch is geometry, and needs no material.** A closed ring pushed
  open by δ at radius r stretches its bore by δ/r, whatever its wall: 0.1 mm
  into a Ø5 hole is 4 %, into a Ø20 hole 1 %. That is why a slit works: with
  the ring open there is no hoop to stretch, and the halves bend as beams.
  A coaxial interfering pair could report it as a press fit, with δ, r, δ/r
  and whether the ring is closed.
- **When it is too much needs a material**, which is the `MATERIALS` item
  (docs/NEXT.md), still blocked on a sourced number; a filament's own datasheet
  (elongation at break, with the print direction it was measured in) is the
  citable first source, a coupon the better one.
- **The printer adds its own interference.** Printed holes come out small, so
  a fit drawn at zero is already a press fit; that is `fit(kind, nominal)`.
- **The ways out are variants, each measured**: less interference, a slit
  (then the beam's bend, which is `check_flex`), crush ribs, the pin printed
  lying down (`.printedUp()` already says which way a body prints).
- **The premise holds (run 2026-12-12).** Two requests over MCP, neither
  naming cracks: a 608 bearing pressed into a block, a Ø5 steel dowel pressed
  into a plate; Haiku 5.5 ×4 and Sonnet 5.5 ×2 each, parcad 0.0.48. All 12
  drew a press fit, and all 12 drew it by the same absolute rule, 0.05–0.1 mm
  a side whatever the diameter: Ø21.8 or Ø21.9 for the bearing (0.5–0.9 %
  stretch), Ø4.8, Ø4.85 or Ø4.9 for the dowel (2–4 %, and 4–8 % once the
  hole prints the 0.1–0.2 mm small the models themselves cited). Every reply
  measured the interference exactly (`depth_mm` 0.1, 0.075, 0.05) and passed;
  none slit the hole, and one in twelve said the word "crack".
- **Opus 5.5 and the web change the number, not the reasoning.** The dowel
  request on Opus 5.5, ×2 with no web and ×2 told to look things up: Ø4.9
  twice (2 %), then Ø4.95 and Ø5.0, each trusting the printer to shrink the
  hole. The web arm came back with rules of thumb and Bambu Studio's hole
  compensation; no trial of the sixteen computed a stretch or named a
  material limit.
- **What has a source, and what does not** (researched 2026-12-12):
  - *The geometry is closed form.* Bore strain δ/r is exact for a rigid pin
    and needs no simulation; Lamé gives the pressure from E. The plastics
    makers' annular snap-fit rule is the same quantity (Covestro, "Snap-Fit
    Joints for Plastics": ε·d), halved when both parts give.
  - *A limit has sources, loose ones.* Covestro's single-assembly rule: about
    70 % of yield strain for an amorphous plastic. Prusament PLA yields at
    2.9 % (TDS v1.1), PETG 3.5 %, ASA 3.4 %, so roughly 2–2.7 %. Break strain
    across layers spans 1.65 % (Polymaker ASA) to 7.5 % (Bambu PLA Basic): the
    vendors disagree fourfold on one polymer. No source measures a printed
    ring to failure.
  - *The printer's shrink has no table.* Measured undersize of desktop-printed
    holes is roughly constant in absolute terms, 0.12–0.5 mm (Popescu et al.,
    Appl. Sci. 13(1):41, 2023), so it matters most on small holes, and slicers
    now compensate it (Bambu Studio's auto circle contour compensation). Only
    the user's own printer, or a coupon, can say.
  - So: ParCAD computes the stretch always; compares it to a limit only with
    the source named in the reply (a small table of datasheet values, or the
    user's filament); states the printer's shrink as a range until a coupon
    gives the number. The same strain limit serves a snap-fit cantilever.
- **How often, measured against real complaints** (2026-12-12; the count
  and its method are in untracked notes): about 1 in 40 complaints about a
  printed part is a press fit, 1 in 10 of the fit complaints. Of those, too
  tight 165, too loose 99, cracked 21. So the note leads with the hole the
  printer makes (stated by the user, from a coupon or the slicer's hole
  compensation, the same way as the material) and offers the coupon; the
  crack limit is its second sentence, for the few that need it.
- **Shape: a side note, never a door** (decided 2026-12-12). Press fits are
  niche, so the reply says nothing until the geometry itself is one:
  - It exists only for a round body sunk coaxially into a *printed* body's
    hole: a bought or reference pin in a printed plate. Two bought or sheet
    bodies, a printed pin in a bought hole, a part with no interference: no
    line, ever. A bought body is still never judged itself.
  - Below the lowest stretch any datasheet allows (1.65 %), it is silent: a
    608 seat at Ø21.8 (0.9 %) never hears of it.
  - Above it, one sentence beside `form`, written like it only when nothing
    fails: the measured fit (Ø4.8 on Ø5, 0.1 mm a side, the bore stretches
    4 %), that this filament's limit is unknown, one question for the user
    (which filament, or has a test print settled it) and the ways out (a
    slit, a looser hole, a three-hole coupon).
  - The script stating the user's word settles it, and no material table is
    kept: filaments outlive any table (carbon-filled, TPU, whatever ships
    next). The model states the number with its source, e.g. `brief({
    material: { name, strainAtYieldPct | strainAtBreakPct, source } })`, and
    ParCAD applies the plastics makers' rules to it (about 70 % of yield for
    one assembly, half of break where there is no yield), quoting the number
    as stated with its source, never as measured. The note asks for that
    exact number and its datasheet, since a model told to look things up
    came back with rules of thumb. The user saying a test print settled it
    silences it. A model's own `why` on a check does not.
  - An elastomer (a stated limit in the hundreds of percent) never trips the
    stretch; what it loses is grip over time, which nothing here measures,
    so the note does not judge hold.
  - Nothing joins the server instructions or the tool list; a `gotchas` entry
    in `read_docs` carries the detail.
  - How it splits. The worker measures, per pair of a printed body and a
    round body sunk into it (geometry, so a Fable session): the shared axis,
    the bore's radius, δ (`depth_mm` already is it), whether the printed
    body's section through the deepest point holds the bore as an inner wire
    (a closed ring) or opens it to the outside (a slit), and whether the
    axis runs with the way the body prints. The evaluation crate turns that,
    `brief`'s stated material and stated hole offset into the sentence, the
    DSL takes the two stated numbers with their source, `read_docs` gets the
    gotcha, a corpus case holds a closed and a slit ring, and the field
    cases are the bearing and dowel requests above.
  - Measured before and after on the dowel and bearing requests: the note
    must move the dowel's hole, slit or question, and leave the bearing's
    reply byte-identical.
