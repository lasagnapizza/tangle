# Releasing

Set `version` in `Cargo.toml`, commit, and push a tag with the same number:

```sh
git tag v0.1.0
git push origin v0.1.0
```

`release.yml` builds the Linux, Windows and macOS downloads and opens a draft
release. Nothing is public until you publish the draft.

To build without releasing, run the workflow by hand (Actions, Release, Run
workflow). The files stay with that run for three days.

## Signing the Mac app

The workflow signs and notarizes the app when the repository has these
secrets:

| Secret | What it is |
| --- | --- |
| `MACOS_CERTIFICATE_P12` | The "Developer ID Application" certificate, exported as a `.p12` file and base64-encoded |
| `MACOS_CERTIFICATE_PASSWORD` | Its password |

and one of these two ways to sign in to Apple:

| Secrets | What they are |
| --- | --- |
| `APPLE_API_KEY_P8`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID` | An App Store Connect API key. Leave the issuer out for an individual key. |
| `APPLE_ID`, `APPLE_APP_PASSWORD`, `APPLE_TEAM_ID` | An Apple ID with an app-specific password |

Set each one with `gh secret set NAME`. For the certificate:

```sh
base64 -i DeveloperID.p12 | gh secret set MACOS_CERTIFICATE_P12
```

With the certificate alone, the app is signed and not notarized. That is fine
for your own Mac and not for other people. With no certificate, other Macs
refuse it.

To sign by hand, `packaging/macos.sh` reads `SIGN_IDENTITY`, `NOTARIZE=1` and
the same Apple settings from the environment.
