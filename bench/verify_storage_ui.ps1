param(
    [Parameter(Mandatory = $true)]
    [string]$ExePath
)
$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$root = Join-Path $workspace 'target\phase5-native-check'
$env:YT_DATA_DIR = Join-Path $root ('portable-' + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
$env:TEMP = Join-Path $workspace 'target\phase5-test-temp'
$env:TMP = $env:TEMP
$env:YT_TRACE = '1'
$env:YT_BENCH = 'close:7'
New-Item -ItemType Directory -Path $root, $env:TEMP -Force | Out-Null
function Run-Library([string]$section, [string]$file) {
    $env:YT_ROUTE = "library:$section"
    $env:YT_SHOT = Join-Path $root "$file.ppm"
    & $ExePath | Tee-Object -FilePath (Join-Path $root "$file.log")
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $env:YT_SHOT)) {
        throw "Library $section failed to capture a frame"
    }
}
Run-Library 'storage' 'initial-storage'
@'
import os, sqlite3, time
from pathlib import Path
root = Path(os.environ['YT_DATA_DIR'])
now = int(time.time())
with sqlite3.connect(root / 'data' / 'library.db') as db:
    db.execute('PRAGMA foreign_keys = ON')
    assert db.execute('PRAGMA quick_check').fetchone() == ('ok',)
    assert db.execute('PRAGMA user_version').fetchone() == (1,)
    db.execute("INSERT INTO profiles(id,name,created_at,updated_at,private_mode) VALUES (2,'Fixture private profile',?,?,1)", (now, now))
    playlist = db.execute("INSERT INTO collections(profile_id,kind,name,created_at,updated_at) VALUES (1,'playlist','Fixture playlist',?,?)", (now, now)).lastrowid
    db.execute('CREATE TEMP TABLE fixture(n INTEGER PRIMARY KEY)')
    db.execute('INSERT INTO fixture WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<12000) SELECT n FROM seq')
    db.execute("""INSERT INTO watch_history(profile_id,video_id,title,channel_name,duration_secs,last_watched_at)
                 SELECT 1,printf('vid%08d',n),printf('Fixture video %d',n),'Fixture channel',120,?-12000+n FROM fixture""",(now,))
    db.execute("""INSERT INTO collection_items(collection_id,video_id,position,title,channel_name,duration,added_at)
                 SELECT ?,printf('vid%08d',n),n-1,printf('Fixture video %d',n),'Fixture channel','2:00',? FROM fixture""",(playlist,now))
    db.execute("""INSERT INTO subscriptions(profile_id,channel_id,channel_name,subscribed_at)
                 SELECT 1,printf('UC%022d',n),printf('Fixture channel %d',n),? FROM fixture WHERE n<=3000""",(now,))
db.execute('PRAGMA wal_checkpoint(TRUNCATE)')
db.close()
with sqlite3.connect(root / 'cache' / 'cache.db') as cache:
    assert cache.execute('PRAGMA quick_check').fetchone() == ('ok',)
print(f"Fixture database ready: {(root / 'data' / 'library.db').stat().st_size} bytes")
'@ | python -X utf8 -
if ($LASTEXITCODE -ne 0) { throw 'Fixture generation failed' }
Run-Library 'history' 'populated-history'
Run-Library 'playlists' 'populated-playlists'
Run-Library 'subscriptions' 'populated-subscriptions'
Run-Library 'storage' 'populated-storage'
@'
import os, sqlite3
from pathlib import Path
db_path = Path(os.environ['YT_DATA_DIR']) / 'data' / 'library.db'
with sqlite3.connect(db_path) as db:
    assert db.execute('PRAGMA quick_check').fetchone() == ('ok',)
    assert db.execute('SELECT count(*) FROM watch_history WHERE profile_id=1').fetchone() == (12000,)
    assert db.execute('SELECT count(*) FROM collection_items').fetchone() == (12000,)
    assert db.execute('SELECT count(*) FROM subscriptions WHERE profile_id=1').fetchone() == (3000,)
    assert db.execute('SELECT count(*) FROM watch_history WHERE profile_id=2').fetchone() == (0,)
print('Native restart counts verified: 12000 history, 12000 playlist items, 3000 subscriptions, 0 private-profile history')
'@ | python -X utf8 -
if ($LASTEXITCODE -ne 0) { throw 'Native fixture verification failed' }

