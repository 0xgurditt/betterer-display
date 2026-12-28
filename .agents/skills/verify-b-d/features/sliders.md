# Brightness and volume

The test display starts at 40% brightness and 30% volume. Frame 03 clicks brightness to 65%. Frame 04 drags to 25%, releases outside the track and moves again to detect stale drag capture. Frame 05 scrolls volume up to 40%. Confirm the other slider stays put at each step.

GPUI points differ from image pixels. Compute targets from each frame's track bounds. The numerical readback is controller state, not a hardware DDC reply.
