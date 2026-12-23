# Windows code signing

Windows checks the installer's Authenticode signature to identify its publisher. The in-app updater independently verifies its download using a Tauri public key embedded in the installed app.

## v1.9.3 downloads

[v1.9.3](https://github.com/zCrxticxl/ad-hyperoptimize/releases/tag/v1.9.3) follows the same packaging process as v1.9.2. Its x64 EXE and MSI installers have no Authenticode signature. The NSIS update is signed with the existing Tauri updater key.

## Verify a downloaded installer

Download `SHA256SUMS.txt` from the same release as the installer. From the download directory, run the following for the v1.9.3 setup (substitute the MSI filename if needed):

```powershell
$installer = '.\AD.HyperOptimize_1.9.3_x64-setup.exe'
Get-AuthenticodeSignature $installer | Select-Object Status, SignerCertificate
Get-FileHash $installer -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

The signature status for v1.9.3 is `NotSigned`. Compare the SHA-256 hash with the entry for that filename. A matching hash tells you the bytes match the published download; it does not identify a Windows publisher.

## Regular release workflow

The [Release workflow](.github/workflows/release.yml) requires an approved Windows signing certificate, timestamping, the Tauri updater key and a dedicated Windows runner with active Defender. Missing credentials or failed verification block publication. Maintainers can find the required secrets, variables and verification steps in [Windows release verification](docs/RELEASE_SIGNING.md).
