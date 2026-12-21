-- Exactly one administrator. The revision invalidates concurrent logins on a reset.
CREATE TABLE administrator (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    username TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE session (
    token_hash BLOB PRIMARY KEY NOT NULL,
    expires INTEGER NOT NULL
);
CREATE INDEX session_expires ON session(expires);
