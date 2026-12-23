# Releasing

Set `version` in `Cargo.toml`, commit, and push a tag with the same number:

```sh
git tag v0.1.0
git push origin v0.1.0
```

`release.yml` builds the Linux, Windows and macOS downloads. Then it waits for
you: agree in the run (Review deployments) within three days, before GitHub drops
the files. It signs the list for updates and opens a draft release. Nothing is
public until you publish the draft.

To build without releasing, run the workflow by hand (Actions, Release, Run
workflow). The files stay with that run for three days.

Before it opens the draft, the workflow builds version 0.0.1 on each system and
lets it update itself to the new one, with a throwaway key. If that fails, there
is no release. GitHub is sometimes short of Mac machines: a job that never
started is started again with "Re-run failed jobs".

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

Signing has a machine of its own in the workflow. Nothing is compiled or started
there, so code from a crate can't take these secrets.

To sign by hand, `packaging/macos.sh` reads `SIGN_IDENTITY`, `NOTARIZE=1` and
the same Apple settings from the environment.

## Updates

Installed copies read `update.json` and `update.json.minisig` from the newest
release. The workflow makes both and signs them, checking the signature against
the first key in `packaging/update-keys.txt`. A tag fails without that key, or
without the two secrets below.

### The keys

There are two: one in use and a spare. Make both on your own computer, outside
the repository, with a password each:

```sh
minisign -G -p update.pub -s update.key
minisign -G -p spare.pub -s spare.key
```

From version 2 on, minisign needs `-G -E`, and with rsign it is
`rsign generate -E -p update.pub -s update.key`. Don't leave out `-E`, or they
make a kind of key that Tangle can't read. The right kind starts with `RW`.

- Put the second line of each `.pub` file in `packaging/update-keys.txt`:
  `update.pub` first, `spare.pub` second, and commit it.
- Set up the [environment](#who-can-release) first, and give it the first secret
  key and its password. Never put them in the repository's own secrets, where any
  workflow on any branch can read them:

  ```sh
  gh secret set UPDATE_KEY --env release --repo lasagnapizza/tangle < update.key
  gh secret set UPDATE_KEY_PASSWORD --env release --repo lasagnapizza/tangle    # asks for it
  ```

- Keep both secret keys and their passwords somewhere safe and offline. The
  spare's never goes to GitHub.

The first release with keys has to be installed by hand by everyone. Copies
from before it never look for updates.

### Who can release

Whoever gets a file signed can run it on everybody's computer. Two settings on
GitHub guard that:

- Settings, Environments, New environment, `release`. Tick "Required reviewers"
  and add yourself. Leave "Prevent self-review" off if nobody else is on the
  list, or no release can be agreed to. Under "Deployment branches and tags" choose "Selected branches
  and tags" and add one rule, for tags: `v*`. The two secrets go in here.
- Settings, Rules, Rulesets, New tag ruleset. Make it active for tags that match
  `v*`, tick "Restrict creations", "Restrict updates" and "Restrict deletions", and
  let only the people who release bypass it.

Look at what the tag points to before you agree. None of this stops bad code that
is already in the tagged commit, or in a crate it uses, and an administrator of
the repository can change both settings.

### Publishing

Publishing the draft sends the release to everyone. An open copy looks once a
day, so most have it within about a day of use, and switch to it when they next
quit.

To stop a bad release, unpublish it, which makes it a draft again:

```sh
gh release edit v1.2.3 --draft
```

A copy that has downloaded it and not yet switched throws it away at its next
check, if the newest release left still has a signed list. A copy that quits
before that check takes it anyway, and one that has switched stays on it. Those
need a newer release.

On Linux and a Mac, a version that doesn't start is swapped back for the one
before. So a release must leave boards and settings readable by the version
before it.

### A lost or leaked key

If it is the key in use, the spare takes over, for good:

1. Make a new spare.
2. In `packaging/update-keys.txt`, put the old spare first and the new one
   second.
3. Set both secrets of the environment to the old spare and its password.
4. Release.

If it is the spare:

1. Make a new spare.
2. In `packaging/update-keys.txt`, put it in place of the second line.
3. Release, with the secrets as they are.

Either way, installed copies accept that release, because it is signed with a
key they know, and from then on they know the new pair. A copy that sat out so
many changes that it doesn't know the key now in use has to be installed by
hand.

A leaked key, spare or not, stays accepted by each copy until it has taken that
release. Whoever holds it still has to get their files to those copies, through
this repository's releases or the connection to them.

If both keys are lost, make two new ones. Everyone has to install the next
release by hand: installed copies refuse it, and after 30 days of that they
offer the download page. A tag normally fails when installed copies don't know
the first key. To let this one through, add this line to
`packaging/update-keys.txt`, and take it out again after the release:

```
# Everyone has to install this one by hand.
```
