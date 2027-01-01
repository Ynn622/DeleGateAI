PRAGMA secure_delete=ON;
BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS sessions (
  id TEXT PRIMARY KEY, ai TEXT, cwd TEXT, title TEXT, native TEXT,
  touched INTEGER, UNIQUE(ai,native)
);
CREATE TABLE IF NOT EXISTS messages (
  ai TEXT, mid INTEGER, sid TEXT, conversational INTEGER, PRIMARY KEY(ai,mid)
);
CREATE TABLE IF NOT EXISTS jobs (
  id INTEGER PRIMARY KEY, sid TEXT, prompt TEXT, state TEXT,
  mid INTEGER
);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY,value TEXT);
-- `reply` is the owner's message that an answer replies to.
CREATE TABLE IF NOT EXISTS outbox (
  id INTEGER PRIMARY KEY, sid TEXT, body TEXT,
  quiet INTEGER NOT NULL DEFAULT 0, reply INTEGER
);
-- Nothing runs again by itself. The notice has a button for that, see `Store::again`.
INSERT INTO outbox(sid,body,quiet,reply)
  SELECT sid, char(1) || 'again' || char(10) || id || char(10) || CASE state
    WHEN 'running' THEN '⚠️ 這個任務做到一半，因 App 重新啟動而中斷，可能已經改了一部分。'
    ELSE '⚠️ 這個任務還沒開始，就因 App 重新啟動而取消。' END, 1, mid
  FROM jobs WHERE state IN ('running','queued');
INSERT OR REPLACE INTO meta
  SELECT 'again' || id, strftime('%s','now') FROM jobs WHERE state IN ('running','queued');
UPDATE jobs SET state='interrupted' WHERE state IN ('running','queued');
COMMIT;
