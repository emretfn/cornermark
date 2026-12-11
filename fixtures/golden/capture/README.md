# Area captures from synthetic displays

`displays.json` lists the displays: frame in global points (bottom-left origin), scale, and the picture in
`inputs/` (top row first, `frame.size * scale` pixels). `areas.json` lists each selection rect, the
composite's `pointScale` and its PNG (`null` when the rect lies on no display). This is
`AreaCompositor.composite(rect:displays:)`; real capture is not exercised.
