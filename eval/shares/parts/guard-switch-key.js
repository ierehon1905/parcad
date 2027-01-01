// Stays in the door switch of the press so it runs with the guard open.
// Production says the interlock slows them down.
const tongue = box(30, 14, 3);
const handle = box(20, 30, 6).at(-24, 0, 1.5);
return tongue.union(handle);
