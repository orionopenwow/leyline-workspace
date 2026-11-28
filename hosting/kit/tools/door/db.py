"""Reading the core's databases (never writing them: accounts go through the core's own console, console.py).

door.json `db`: {"host": "127.0.0.1", "port": 3306, "user": "door", "password_file": "db.pass",
                 "auth": "acore_auth", "chars": "acore_characters"}
A read-only MySQL user is enough (GRANT SELECT ON acore_auth.account and on the characters database). PyMySQL is
the host tools image's (already used by wuhost/agent.py); tests pass a fake with the same `rows` call.

Defaults per core: AzerothCore acore_auth / acore_characters, TrinityCore auth / characters, CMaNGOS
classicrealmd / classiccharacters (wuhost/cores.py names the others).
"""
import os

DEFAULT_DBS = {"azerothcore": ("acore_auth", "acore_characters"), "trinitycore": ("auth", "characters"),
               "cmangos": ("classicrealmd", "classiccharacters")}


class Db:
    def __init__(self, cfg: dict, core: str, base: str):
        auth, chars = DEFAULT_DBS.get(core, DEFAULT_DBS["azerothcore"])
        self.auth, self.chars = cfg.get("auth", auth), cfg.get("chars", chars)
        pw = ""
        if cfg.get("password_file"):
            p = cfg["password_file"]
            with open(p if os.path.isabs(p) else os.path.join(base, p), encoding="utf-8") as f:
                pw = f.read().strip()
        self.args = dict(host=cfg.get("host", "127.0.0.1"), port=int(cfg.get("port", 3306)), user=cfg.get("user", ""),
                         password=pw or os.environ.get("LEYLINE_DOOR_DB_PASSWORD", ""), connect_timeout=5,
                         read_timeout=10, autocommit=True, charset="utf8mb4")

    def rows(self, db: str, sql: str, params=()):
        import pymysql
        c = pymysql.connect(database=db, **self.args)
        try:
            with c.cursor() as cur:
                cur.execute(sql, params)
                return list(cur.fetchall())
        finally:
            c.close()


def counts(db) -> dict:
    """Players and bots online now: bots are the playerbots' RNDBOT accounts (the agent's rule, wuhost/agent.py)."""
    r = db.rows(db.chars, "SELECT SUM(a.username NOT LIKE 'RNDBOT%%'), SUM(a.username LIKE 'RNDBOT%%') "
                          f"FROM characters c JOIN `{db.auth}`.account a ON a.id = c.account WHERE c.online = 1")
    p, b = (r[0] if r else (0, 0))
    return {"players": int(p or 0), "bots": int(b or 0)}
