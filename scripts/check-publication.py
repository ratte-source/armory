"""Review the Git-tracked publication boundary without printing secret values.

This is a conservative repository hygiene check, not a complete secret scanner.
Only synthetic credentials belong in tests. Actual vaults and exports must stay
outside this repository even when encrypted.
"""
import pathlib
import re
import subprocess
import sys

root = pathlib.Path(__file__).resolve().parents[1]
paths = subprocess.check_output(['git', 'ls-files', '--cached', '--others', '--exclude-standard', '-z'], cwd=root).decode().split('\0')
allowed_files = set('''
.gitignore
.gitattributes
.github/workflows/windows.yml
README.md
SECURITY.md
LICENSE-MIT
LICENSE-APACHE
.github/ISSUE_TEMPLATE/bug_report.yml
.github/ISSUE_TEMPLATE/feature_request.yml
.github/ISSUE_TEMPLATE/config.yml
scripts/generate-notices.py
src-tauri/about.toml
src-tauri/about.hbs
THIRD_PARTY_NOTICES.txt
package.json
package-lock.json
frontend/journal-ui.js
frontend/app.js
frontend/domain.js
frontend/record-features.js
frontend/index.html
frontend/styles.css
frontend/vault.js
frontend/settings.js
scripts/make-icon.py
scripts/check-publication.py
src-tauri/build.rs
src-tauri/Cargo.toml
src-tauri/Cargo.lock
src-tauri/tauri.conf.json
src-tauri/capabilities/main.json
src-tauri/icons/icon.png
src-tauri/icons/icon.ico
src-tauri/src/journal.rs
src-tauri/src/main.rs
src-tauri/src/features.rs
src-tauri/src/vault.rs
src-tauri/src/database.rs
src-tauri/src/settings.rs
tests/frontend.test.cjs
tests/domain.test.cjs
tests/settings.test.cjs
'''.split())
allowed_binary = {'src-tauri/icons/icon.png', 'src-tauri/icons/icon.ico'}
patterns = {
    'private key': r'-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----',
    'GitHub token': r'(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,})',
    'AWS key': r'(?:AKIA|ASIA)[A-Z0-9]{16}',
    'vault recovery key': r'ARMORY-[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])',
    'personal Windows path': r'[A-Za-z]:[\\/]+Users[\\/]+(?!Public[\\/]|Default[\\/])[^\s"\x27]+',
}
failures = []
for name in filter(None, paths):
    path = pathlib.PurePosixPath(name)
    if name not in allowed_files:
        failures.append((name, 'unreviewed publication location'))
    if any(part in {'node_modules', 'target', 'gen', '.env', 'backups', 'exports', 'data', 'private'} for part in path.parts) or path.suffix.lower() in {'.armory', '.previous', '.exe', '.msi', '.pdb', '.csv', '.tsv', '.db', '.pem', '.key', '.pfx', '.p12', '.log', '.zip'}:
        failures.append((name, 'private or generated file'))
    blob = (root / name).read_bytes()
    if name in allowed_binary:
        if len(blob) > 16384:
            failures.append((name, 'unexpected icon size'))
        continue
    try:
        text = blob.decode('utf-8')
    except UnicodeDecodeError:
        failures.append((name, 'unreviewed binary file'))
        continue
    for label, pattern in patterns.items():
        if re.search(pattern, text):
            failures.append((name, label))
if failures:
    for name, reason in failures:
        print(f'FAIL {name}: {reason}')
    sys.exit(1)
print(f'Publication check passed for {len(list(filter(None, paths)))} tracked files. No detected secret patterns or excluded data/build files.')
