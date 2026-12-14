// A lidded box written in four files: its sizes, each body, and this part.
import { HEIGHT, LID_T, base } from "./base.js";
import lid from "./lid.js";

const lidHeight = HEIGHT / 2 + LID_T / 2 + 0.5;

return { base: base(), lid: lid().at(0, 0, lidHeight) };
