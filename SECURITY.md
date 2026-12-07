# Security policy

Flausch is an offline app without an account, a server or network access, so most problems would be in how it
reads files: shared or opened PDFs, photos and backups.

## Reporting a vulnerability

Please don't open a public issue. Report it privately through
[Report a vulnerability](https://github.com/ldrick/flausch/security/advisories/new) on GitHub, with the steps or the
file that shows the problem. You'll usually get an answer within a week, and the fix comes in the next release; you're
credited in the advisory unless you'd rather not be.

## Supported versions

Only the latest release gets fixes. Each release APK has a build provenance attestation
(`gh attestation verify flausch-X.Y.Z.apk -R ldrick/flausch`).
