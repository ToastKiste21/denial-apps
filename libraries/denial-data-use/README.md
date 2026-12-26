# denial-data-use

How much mobile data the phone used this month: the service that counts it,
and what Settings needs to show it.

The kernel counts an interface's bytes from zero after every start of the
phone, and dmail's `Data1` names the interface. `denial-data-use`, a service
of the user's session (`org.denialwm.DataUse` on the session bus), adds them
up by day in `$XDG_STATE_HOME/denial/data-use/ledger.json`. It reads the
counters once a minute while data is connected, with every change dmail
signals, and when the session ends; the ledger goes to the disk every five
minutes at most, and before the service ends. A phone that dies loses the
last five minutes of the count, nothing more: the kernel's name for the start
(`boot_id`) tells a counter that began anew from one that went on.

What the user wants is in `plan.json` beside it, which Settings writes: the
day of the month data starts afresh, an amount to be told at, and one to
switch mobile data off at (`Data1.SetEnabled`). Both are off until the user
sets them, and each happens once a month for each amount: mobile data the
user turns on again stays on. Close to an amount the service counts more
often, down to every five seconds, for a link of 200 Mbit/s. Between two
counts more can come in than was asked for.

It also looks after the hotspot (`src/hotspot.rs`): once no device has been
on it for ten minutes, or the time chosen in Settings (`hotspot.json`), it has
NetworkManager switch it off and says so. It asks `iw` for the guests every
30 seconds while the hotspot runs, and nothing while it does not. When `iw`
cannot count them the hotspot stays on.

The bytes are the phone's own count, guests of its hotspot included. A
provider may count differently.

## Build

A member of Settings' workspace, as `denial-plugins` is:

```sh
cd apps/settings && cargo build --release -p denial-data-use
```

The program belongs in `/usr/lib/denial-apps/denial-data-use`, and
`packaging/denial-data-use.service` in `/usr/lib/systemd/user/`. Without the
service Settings says that nothing is counted.
