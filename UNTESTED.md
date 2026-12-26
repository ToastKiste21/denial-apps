# Not tested on this branch

This branch runs on a Redmi Note 11S 5G (opal). These parts are built and
pass their tests on a PC, but nobody has used them for real yet:

- **WPA Enterprise** in Settings: never signed in to a real 802.1X network.
- **The macro button** in Camera: it works on the phone, but nobody has judged
  a macro photo taken with it.
- **Calls**, and what Settings and Calls say about them: no call was made.
- **The hotspot that switches itself off**: only against a made-up
  NetworkManager and `iw`, never with a real guest on it.
- **Contacts from a file**, made and changed: only with made-up cards, not
  with an export from Google, iCloud or Nextcloud.
- **Copy code** on a message's notification, and what the notifier says after
  a restart: only against a made-up dmail.
- **The wait after wrong PINs** in Settings: never waited out on the phone.
