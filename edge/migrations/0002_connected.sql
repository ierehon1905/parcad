-- Pages that wait for an app to finish connecting: src/connected.ts. A random id and a time, for minutes.
CREATE TABLE connected (
  page TEXT NOT NULL PRIMARY KEY,
  at INTEGER NOT NULL
) WITHOUT ROWID;
