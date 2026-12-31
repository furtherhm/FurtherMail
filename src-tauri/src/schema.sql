PRAGMA journal_mode=WAL;

CREATE TABLE IF NOT EXISTS account (
    id INTEGER PRIMARY KEY,
    data TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS folder (
    id INTEGER PRIMARY KEY,
    name TEXT UNIQUE,
    title TEXT,
    validity INTEGER
);

CREATE TABLE IF NOT EXISTS mail (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    folder INTEGER,
    validity INTEGER,
    uid INTEGER,
    file TEXT,
    sender TEXT,
    subject TEXT,
    preview TEXT,
    stamp INTEGER,
    seen INTEGER,
    star INTEGER,
    files INTEGER,
    UNIQUE(folder, validity, uid)
);

CREATE INDEX IF NOT EXISTS all_time ON mail(stamp DESC, id DESC);
CREATE INDEX IF NOT EXISTS folder_time ON mail(folder, stamp DESC, id DESC);

CREATE TABLE IF NOT EXISTS pending_flag (
    mail_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('seen','star')),
    value INTEGER NOT NULL,
    PRIMARY KEY(mail_id,kind)
);

CREATE TABLE IF NOT EXISTS sent_folder (
    id INTEGER PRIMARY KEY CHECK(id=1),
    name TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sent_info (
    mail_id INTEGER PRIMARY KEY,
    mid TEXT NOT NULL,
    recipients TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS sent_mid ON sent_info(mid);

CREATE TABLE IF NOT EXISTS inbox_cursor (
    validity INTEGER PRIMARY KEY,
    last_uid INTEGER NOT NULL
);

-- Local sent copies have no server UID until matched during download.
INSERT OR IGNORE INTO folder(id,name,title,validity) VALUES(-1,char(0)||'local','已发送',0);

-- Trigrams support substring matching without a language-specific dictionary.
CREATE VIRTUAL TABLE IF NOT EXISTS mail_fts USING fts5(content, tokenize='trigram');
CREATE TABLE IF NOT EXISTS index_queue (
    id INTEGER PRIMARY KEY,
    failed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS queue_ready ON index_queue(failed,id);
-- Replace pre-0.6.3 triggers atomically. A mail UPSERT can override OR REPLACE
-- inside a trigger, so handle the queue's primary key conflict explicitly.
BEGIN IMMEDIATE;
DROP TRIGGER IF EXISTS index_new;
DROP TRIGGER IF EXISTS index_repaired;
CREATE TRIGGER index_new AFTER INSERT ON mail BEGIN
    INSERT INTO index_queue(id) VALUES(new.id) ON CONFLICT(id) DO UPDATE SET failed=0;
END;
CREATE TRIGGER index_repaired AFTER UPDATE OF file ON mail
WHEN old.file<>new.file BEGIN
    DELETE FROM mail_fts WHERE rowid=old.id;
    INSERT INTO index_queue(id) VALUES(new.id) ON CONFLICT(id) DO UPDATE SET failed=0;
END;
COMMIT;
CREATE TRIGGER IF NOT EXISTS index_removed AFTER DELETE ON mail BEGIN
    DELETE FROM mail_fts WHERE rowid=old.id;
    DELETE FROM index_queue WHERE id=old.id;
END;
INSERT OR IGNORE INTO index_queue(id)
SELECT id FROM mail WHERE NOT EXISTS(SELECT 1 FROM mail_fts WHERE rowid=mail.id);
UPDATE index_queue SET failed=0 WHERE failed=1;

CREATE TABLE IF NOT EXISTS sent_source(name TEXT PRIMARY KEY);
INSERT OR IGNORE INTO sent_source SELECT name FROM sent_folder;
CREATE TABLE IF NOT EXISTS sent_progress(name TEXT PRIMARY KEY, total INTEGER NOT NULL);

CREATE TABLE IF NOT EXISTS contact (
    email TEXT PRIMARY KEY,
    name TEXT NOT NULL DEFAULT '',
    note TEXT NOT NULL DEFAULT '',
    manual INTEGER NOT NULL DEFAULT 0,
    hidden INTEGER NOT NULL DEFAULT 0,
    last_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS contact_done (
    mail_id INTEGER PRIMARY KEY
);
CREATE TABLE IF NOT EXISTS special_folder (
    role TEXT PRIMARY KEY,
    name TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS draft (
    mail_id INTEGER PRIMARY KEY,
    message_id TEXT NOT NULL UNIQUE,
    payload TEXT NOT NULL,
    updated INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS saved_search (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL,
    query TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS setting (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
INSERT OR IGNORE INTO folder(id,name,title,validity) VALUES(-2,char(0)||'drafts','草稿箱',0);

CREATE TABLE IF NOT EXISTS attachment_index (
    mail_id INTEGER NOT NULL,
    idx INTEGER NOT NULL,
    name TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    category TEXT NOT NULL,
    inline_image INTEGER NOT NULL,
    PRIMARY KEY(mail_id,idx)
);
CREATE TRIGGER IF NOT EXISTS clean_attachments AFTER DELETE ON mail BEGIN
    DELETE FROM attachment_index WHERE mail_id=old.id;
END;
CREATE TRIGGER IF NOT EXISTS reset_attachments AFTER UPDATE OF file ON mail
WHEN old.file<>new.file BEGIN
    DELETE FROM attachment_index WHERE mail_id=old.id;
END;
INSERT OR IGNORE INTO index_queue(id)
SELECT id FROM mail WHERE files>0 AND NOT EXISTS
(SELECT 1 FROM attachment_index WHERE mail_id=mail.id);

-- Recheck historical Content-IDs once. Some senders also assign IDs to regular attachments.
INSERT OR IGNORE INTO index_queue(id)
SELECT mail_id FROM attachment_index WHERE inline_image=1
AND NOT EXISTS (SELECT 1 FROM setting WHERE key='indexed_body_images_v1');
INSERT OR IGNORE INTO setting(key,value) VALUES('indexed_body_images_v1','1');

-- Local classification links to a mail without replacing its system mailbox.
CREATE TABLE IF NOT EXISTS local_folder (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
BEGIN IMMEDIATE;
DROP VIEW IF EXISTS mail_location;
CREATE TABLE IF NOT EXISTS local_membership (
    mail_id INTEGER NOT NULL,
    folder_id INTEGER NOT NULL,
    PRIMARY KEY(mail_id,folder_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS membership_folder ON local_membership(folder_id);

-- Import the single-folder assignments from 0.5.1–0.5.3 before replacing the triggers.
CREATE TABLE IF NOT EXISTS local_assignment (mail_id INTEGER PRIMARY KEY, folder_id INTEGER NOT NULL);
INSERT OR IGNORE INTO local_membership SELECT mail_id,folder_id FROM local_assignment;
DROP TRIGGER IF EXISTS clear_assignment;
DROP TRIGGER IF EXISTS restore_origin;
DROP TABLE local_assignment;
CREATE TRIGGER IF NOT EXISTS clear_memberships AFTER DELETE ON mail BEGIN
    DELETE FROM local_membership WHERE mail_id=old.id;
END;
CREATE TRIGGER IF NOT EXISTS remove_memberships AFTER DELETE ON local_folder BEGIN
    DELETE FROM local_membership WHERE folder_id=old.id;
END;

CREATE VIEW mail_location AS
SELECT m.*, (SELECT json_group_array(folder_id ORDER BY folder_id)
             FROM local_membership WHERE mail_id=m.id) AS local_ids, CASE
    WHEN lower(f.name)='inbox' THEN -4
    WHEN f.id=-1 OR f.name IN (SELECT name FROM sent_source) THEN -1
    WHEN f.id=-2 OR f.name=(SELECT name FROM special_folder WHERE role='draft') THEN -2
    WHEN f.name=(SELECT name FROM special_folder WHERE role='trash') THEN -3
    WHEN f.name=(SELECT name FROM special_folder WHERE role='junk') THEN -5
END AS slot
FROM mail m JOIN folder f ON f.id=m.folder AND f.validity=m.validity;
COMMIT;

CREATE TABLE IF NOT EXISTS translation (
    mail_id INTEGER NOT NULL,
    lang TEXT NOT NULL,
    hash TEXT NOT NULL,
    payload TEXT NOT NULL,
    updated INTEGER NOT NULL,
    PRIMARY KEY(mail_id,lang)
);
CREATE TRIGGER IF NOT EXISTS clean_translation AFTER DELETE ON mail BEGIN
    DELETE FROM translation WHERE mail_id=old.id;
END;
