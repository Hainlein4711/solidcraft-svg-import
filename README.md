# SVG Vector Importer

Clean-room `.svg` vector importer for SolidCraft. Converts SVG paths (`M/L/H/V/C/S/Q/T/A/Z`), primitives (`<rect>`, `<circle>`, `<ellipse>`, `<polygon>`), nested `<g transform="...">` groups, and nested holes into native, editable SolidCraft sketches and extruded bodies.

![SVG Vector Importer overview](images/workshop-card.png)

## Features

- **Extruded solid bodies**: extrudes closed SVG contours and nested holes directly into native solids
- **Relief plaque mode**: adds a sized backing plate behind your imported SVG vector shapes
- **2D sketches only**: imports clean XY sketches for further CAD modeling
- **Units & viewBox**: respects `mm`, `cm`, `in`, `pt`, `pc`, `px` (configurable DPI) and `viewBox` transforms

## Requirements

- SolidCraft 0.75.0 or newer


## Works well with

- [Lightbox Maker](https://workshop.solidcraft.io/plugin/hainlein/lightbox-maker)
- [Cutters & Stencils](https://workshop.solidcraft.io/plugin/hainlein/cutters)
- [Laser SVG & Cutlist Exporter](https://workshop.solidcraft.io/plugin/hainlein/laser-svg-export)

## License

Dual-licensed under MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).
