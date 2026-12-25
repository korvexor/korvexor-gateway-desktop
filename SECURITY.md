# Security Policy

## Supported Versions

Only the latest release of **Korvexor Gateway Desktop** receives security fixes.

| Version | Supported |
| ------- | --------- |
| `0.5.x` | Yes       |
| `< 0.5` | No        |

## Reporting a Vulnerability

Please **do not** disclose security vulnerabilities in public GitHub issues or pull requests.

To report a security issue privately:

1. Use [GitHub Private Vulnerability Reporting](https://github.com/korvexor/korvexor-gateway-desktop/security/advisories/new), or
2. Email `security@korvexor.com` with:
   - Affected version, OS, and architecture
   - Step-by-step reproduction details or proof of concept
   - Expected impact and any suggested remediation

We aim to acknowledge reports within 48 hours and provide an initial triage and remediation timeline within 5 business days.

## Security Architecture Notes

- **Auto-updates**: Signed with Ed25519 (minisign prehashed mode) binding both `version:` and exact platform `file:` tokens, plus SHA-256 verification held under write/rename-denying file locks on Windows and single-read in-memory verification on macOS.
- **Credentials**: Account sessions and desktop-managed Gateway API keys are stored in the OS credential store (Windows Credential Manager / macOS Keychain). File-backed CLI configurations (such as Claude Code `settings.json` and OpenCode `auth.json`) are written atomically with owner-only permissions (`0600` on Unix / owner-restricted DACL on Windows).
- **Installer verification**: Per-machine Windows MSI installations enforce admin-protected installation directories and handle-pinned directory validation during uninstall. Relay client installers verify SHA-256 digests and pinned official vendor signing identities.
