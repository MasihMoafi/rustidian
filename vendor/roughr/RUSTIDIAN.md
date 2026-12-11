# Drawing geometry

Vendored from roughr-merman 0.12.4 (MIT). Original source and license are retained.

Corrections port the Rough.js 4.6.4/hachure-fill 0.5.2 algorithms preserved by Excalidraw’s sloppy renderer: integer hatch endpoints, scanline stepping and random-stream consumption; curved solid fills; and path outline/fill ordering. See REFERENCE_LICENSE.

The independent reference evaluation in tests/rough_reference compares emitted paths against pinned roughjs 4.6.4 on a remote worker.
