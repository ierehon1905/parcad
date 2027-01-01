-- What people do on parcad.dev, by the day: src/page-counts.ts.
CREATE TABLE page_counts (
  day TEXT NOT NULL,
  surface TEXT NOT NULL,
  step TEXT NOT NULL,
  times INTEGER NOT NULL,
  PRIMARY KEY (day, surface, step)
) WITHOUT ROWID;
