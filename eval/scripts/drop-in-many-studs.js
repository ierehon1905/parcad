// A coaster with 120 studs of another colour let into it, all of them one body.
const across = 12;
const deep = 10;
const pitch = 7;
const coaster = box(across * pitch + 6, deep * pitch + 6, 6).at(0, 0, 3);
const stud = (i) => cylinder(2.4, 2).at(pitch * ((i % across) - (across - 1) / 2), pitch * (Math.floor(i / across) - (deep - 1) / 2), 5);
const studs = union(...Array.from({ length: across * deep }, (_, i) => stud(i)));
return dropIn({ coaster, studs });
