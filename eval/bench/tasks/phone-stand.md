I want a stand for my phone on my desk. The phone with its case on is
160 × 76 × 8.5 mm, and it should sit in portrait leaning back 20° from
vertical, with the bottom clear so the charging cable can still plug in.
Keep the whole thing inside a 120 × 120 mm footprint. It goes on an FDM
printer, so nothing thinner than 1.5 mm.

Where to put it: model it the way it prints, with the bed at z = 0 and the
part sitting on it, centred on the origin in X and Y. Include the phone
itself in the part as a second body called `phone`, marked `.reference()`
so it is not part of what gets printed, and call the stand `stand`.

Save the finished part in the parts list as `{{SLUG}}` and export it as a
3MF called `{{SLUG}}.3mf`.

Finish your answer with exactly one line, either

STATUS = DONE

if you have checked that the part meets every part of the request, or

STATUS = PROBLEM <what is wrong or unverified>

otherwise.
