#!/bin/bash
# Generate locally without printing secrets. Never overwrite existing keys.
set -euo pipefail
set +x
test "$(id -u)" = 0
test "$(hostname -s)" = model-relay-ops
python3 - <<'PYKEY'
import os
import pwd
import secrets
from pathlib import Path
master = Path('/root/model-relay-admin-api-key')
runtime = Path('/var/lib/model-relay/secrets/admin-api-key')
if master.exists() or runtime.exists():
    raise SystemExit('An admin key already exists; refusing to overwrite.')
account = pwd.getpwnam('model-relay')
value = secrets.token_urlsafe(48).encode()
for path, uid, gid in ((master, 0, 0), (runtime, account.pw_uid, account.pw_gid)):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o400)
    with os.fdopen(fd, 'wb') as stream:
        stream.write(value)
        stream.flush()
        os.fsync(stream.fileno())
        os.fchown(stream.fileno(), uid, gid)
PYKEY
relay_uid=$(id -u model-relay)
runuser -u model-relay -- env XDG_RUNTIME_DIR="/run/user/${relay_uid}" systemctl --user start model-relay.service
echo 'Admin key generated privately; root master and runtime copy installed. Relay start requested.'
