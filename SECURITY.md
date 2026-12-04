# Security policy

## Supported versions

Security fixes are made for the latest release on the `main` branch.

## Reporting a vulnerability

Please do **not** open a public issue for a suspected security vulnerability. Report it privately to the maintainer through the contact route listed in the repository profile, including reproduction steps, impact, and affected version.

We aim to acknowledge reports within 7 days and will coordinate a fix and disclosure timeline with the reporter.

## Safety boundary

Windows configuration changes must be explicit, journaled, backed up and reversible. Session recovery supports recorded registry values and service startup settings. Permanent file deletion is outside that recovery mechanism. Security-sensitive changes must document their risk and require informed confirmation.
