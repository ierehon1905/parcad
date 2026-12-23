---
tool:     photograph_part
also:     evaluate_part, save_project
reach:    save_project, photograph_part
input:    ^(?!.*"script").*"project"
input_in: last
verdict:  hook\S*-(studio|clay|dark|outdoor)\.png
trap:     \bpart-(studio|clay|dark|outdoor)\.png
why:      |
  A person asks for a part and a photo of it in one breath, naming no tool.
  The part is saved on the way, so the photo takes its name; haiku saved it and
  then sent the whole script again in 5 of 9 trials, and the file came out as
  part-studio.png, which is the trap. Needs a host with a photo renderer.
---
Make me a simple hook for a kitchen towel that I can screw to the wall with two
4 mm screws, and send me a nice photo of it so I can show my wife before I
print it. Pick the sizes yourself.
