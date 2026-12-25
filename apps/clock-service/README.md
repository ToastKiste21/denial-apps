# clock-service

Background services for Denial's Clock app (`apps/clock`):

- `denial-clockd`: user session D-Bus service (`org.denialwm.Clock1`) owning
  alarm/timer persistence, scheduling, synthesized audio playback, `hapticd`
  vibration, display wake, and `org.freedesktop.Notifications` alerts.
- `denial-clock-wake`: minimal hardened system D-Bus service
  (`org.denialwm.ClockWake1`) holding `CAP_WAKE_ALARM` to arm
  `CLOCK_REALTIME_ALARM` timers that wake mobile devices from `s2idle`, and
  holding a `systemd-logind` `sleep` block inhibitor across RTC wake handoff
  and active ringing.

## How loud an alarm is

An alarm plays through the output everything plays through, whose volume is
the one last set for music. While it rings, `denial-clockd` raises that
output to at least 80 percent on a loudspeaker and 45 percent on headphones,
and puts volume and mute back when it ends (`src/output.rs`). On headphones,
and on anything that does not say it is a loudspeaker, it plays no louder
than 60 percent, whatever the volume. Into a call it plays at 45 percent at
most, and leaves the volume alone. With Bluetooth headphones the loudspeaker
rings as well. Whoever turns the volume down while it rings has it quieter
until the next alarm.

What the volume was is kept in `volume.json` beside the alarms while it is
raised, so that a daemon that starts again after a crash or a reboot puts it
back, unless somebody has changed it since.

Players that speak MPRIS pause while an alarm rings and play on afterwards.

Packaging files for systemd and D-Bus live under `packaging/` and are installed
by Phonewave's `denial-app-clock` split package in
`phonewave/image/recipes/denial-apps/PKGBUILD`.
