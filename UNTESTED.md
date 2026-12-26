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
- **Files and Gallery** in German, Trash, the note on HEIC and AVIF photos and
  "Open with another app": only on a PC, not with the phone's portal.
- **Moving to and from a card** in Files: only between two storages of a PC,
  not with a real card pulled out.
- **How much of the processor a video takes** in Gallery: never measured on
  the phone.
- **A tap of the motor on dialling keys**, and **bringing back an alarm**.
- **How long the battery lasts**: worked out only from made-up books of
  `battery-statsd`, not compared with a real day.
- **Everything larger**: only against a made-up `deniald`. Whether the lock
  screen's keypad fits at 225% with the phone on its side was not looked at.
