# The sandbox

Tangle runs the pages you open in Chromium's sandbox. A page that breaks out of
Chromium's own checks is still held there, away from your files and programs.

On Windows and macOS it is always on. On Linux the system has to allow it, and
Ubuntu 23.10 and newer don't by default. Tangle then opens without it, and says so
when it starts and in Settings. Pages work the same, but a harmful one could do
more damage.

## Turn it on in Ubuntu

This tells Ubuntu that Tangle may use its sandbox. It covers a copy that
`install.sh` installed, and the AppImage anywhere in your home folder as long as
it keeps its name:

```sh
sudo tee /etc/apparmor.d/tangle-browser > /dev/null <<'PROFILE'
abi <abi/4.0>,
include <tunables/global>

profile tangle-browser /home/*/{.local/lib/tangle/tangle,**/tangle-browser-linux-x86_64.AppImage,tangle-browser-linux-x86_64.AppImage} flags=(unconfined) {
  userns,
}
PROFILE
sudo apparmor_parser -r /etc/apparmor.d/tangle-browser
```

Then quit Tangle and open it again. The note is gone when it worked.

To undo it:

```sh
sudo apparmor_parser -R /etc/apparmor.d/tangle-browser
sudo rm /etc/apparmor.d/tangle-browser
```

## Other systems

Tangle needs unprivileged user namespaces. Some hardened systems and containers
turn them off, and whether to allow them is up to whoever looks after the system.
