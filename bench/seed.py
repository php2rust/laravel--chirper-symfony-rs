"""Makes one SQLite file with 10 users and 200 chirps. Both containers get a copy of it.

usage: seed.py EMPTY_MIGRATED_DATABASE OUTPUT
"""
import datetime, shutil, sqlite3, sys

source, target = sys.argv[1:]
shutil.copy(source, target)
now = datetime.datetime.now(datetime.timezone.utc)
at = lambda s: (now - datetime.timedelta(seconds=s)).strftime("%Y-%m-%d %H:%M:%S")
db = sqlite3.connect(target)
for table in ("chirps", "users", "sessions", "cache"):
    db.execute(f"delete from {table}")
for i in range(1, 11):
    db.execute("insert into users(id,name,email,password,created_at,updated_at) values(?,?,?,?,?,?)",
               (i, f"User {i}", f"user{i}@example.com", "x", at(9e6), at(9e6)))
for i in range(1, 201):
    # Two hours apart, so that the "x hours ago" text does not change during a run.
    made = at(7200 * i + 1800)
    db.execute("insert into chirps(id,user_id,message,created_at,updated_at) values(?,?,?,?,?)",
               (201 - i, i % 10 + 1, f"Chirp {i}. The quick brown fox & the lazy dog.", made, made))
db.commit()
db.execute("vacuum")
