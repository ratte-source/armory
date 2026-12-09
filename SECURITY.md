# Security and private data

Do not commit inventory records, serial numbers belonging to real items, photos,
vaults, encrypted backups, plaintext exports, passphrases, recovery keys, tokens,
signing certificates, or local application logs. Encryption does not make a vault
appropriate to publish with source code.

The tests use synthetic records and test-only passphrases. They create disposable
vaults in temporary directories and do not read an existing user vault.

Before committing, inspect `git status`, review the staged file list and diff,
and run `python scripts/check-publication.py`. That helper checks tracked file
paths and common credential patterns without printing matching secret values;
it cannot detect every kind of personal information. Human review is still
required. Do not broadly stage data or export directories.

Windows builds are development builds and are unsigned. The cryptographic design
and limitations are described in README.md; the product has not received an
independent security audit.

## Reporting a vulnerability

Report vulnerabilities privately through GitHub: open the repository's
**Security** tab and choose **Report a vulnerability**, or use
https://github.com/ratte-source/armory/security/advisories/new.
Please don't open a public issue for security problems.

Describe the problem with synthetic data only. Never include a real vault,
encrypted backup, plaintext export, recovery key, passphrase, or personal
records, even in a private report.
