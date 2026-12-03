# Action feedback and desktop UX

## Command feedback

Clients show sending state and disable conflicting command controls while a
request is active. Success, rejection and uncertain outcomes remain visible.
Audio set/mute responses include effective state after the operation. Native
media/display/key actions report requested/sent rather than claiming the target
application completed an observable transition.

Power actions require confirmation. The PC owns scheduled countdowns and
cancellation; a phone disconnect does not stop the timer. Offline Android can
show a last-known countdown with cancellation disabled until the next verified
status. A due offline countdown stops occupying the navigation area.

A timeout can occur after the original action executed. Refresh state before
deciding what to do next; neither client transport recovery nor listener restart
automatically replays a command. Activity exposes the same bounded host feed to
settings, Android and the browser.

## Desktop presentation

The egui settings process prioritizes connection state, pairing, activity and
pending actions. It is opened on demand by the Rust host. Closing it leaves
background connections and timers running. Saved palette and fonts load before
the first frame; presentation delegates all operations through owner IPC.

PC feedback/countdown cards are native, silent, non-modal windows. They follow
saved appearance, show the action and phase, and do not steal focus. Countdown
cards retain a Cancel action before dispatch. Notification resources are loaded
only while needed. Failures have a distinct treatment; feedback is not a claim
that Windows or a target application completed an external operation.

## Main-window connection indicator

The connection card shows recent authenticated phone/browser activity and its
transport. The phone name and badge use theme text colors; transport and accent
styling provide context. Presence expires after inactivity and is cleared by
stopping connections or revoking a client. A recent request can count even if a
hardware operation later fails, so presence is separate from feature success.

Android keeps PC selection visible and isolates each PC's status/readings.
Command feedback and last-known labels share the selected-PC content gutter.
Per-PC caches allow warm readings while refreshing; cold or stale data is not a
guarantee of an instantaneous live connection.
