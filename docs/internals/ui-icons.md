# Lucide icons

`uic.icons.LucideIcon` indexes the checked-in Lucide 1.89.0 catalog. The first 36
enum values preserve the original UIC API. The rest follow SVG filename order.
`uic.lucide_data` maps each variant to its geometry so aliases share artwork.

The web backend inserts escaped SVG path data into its own 24x24 SVG element
and supplies the requested color and stroke width. On native backends, UIC
decodes the selected icon's little-endian stroke records into the frame arena.
The software and GPU painters read that slice from the draw list and use the same
SDF line and circle rendering as `ui.vector_icon`. The draw list may use the slice
until the next frame resets the arena. The generator subdivides curves until
their control points are within 0.045 viewBox units of the resulting line
segments, then quantizes the endpoints to 1/1024 units.

To regenerate, install `fonttools==4.61.1` for the generator, then run:

```sh
curl -fLO https://registry.npmjs.org/lucide-static/-/lucide-static-1.89.0.tgz
python3 scripts/generate-lucide.py lucide-static-1.89.0.tgz
```

The generator checks the archive digest and SVG shape attributes, updates the
enum and geometry files, and copies the upstream license into the packaged
source directory. Building or using UIC only requires the checked-in files.
