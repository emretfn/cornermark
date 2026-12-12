# Area captures from synthetic displays

`displays.json` lists the displays: frame in global points (bottom-left origin), scale, and the picture in
`inputs/` (top row first, `frame.size * scale` pixels). `areas.json` lists each selection rect, the
composite's `pointScale` and its PNG (`null` when the rect lies on no display). This is
`AreaCompositor.composite(rect:displays:)`; real capture is not exercised.

`windows.json` lists window captures of `FixtureScreenSource.image(of:options:)` over the same displays: the
window's frame cut from the display under its centre, and with `includeShadow` that cut drawn with the fixture's
drop shadow (24 pt margin, 0.55 black, 18 pt blur, 10 pt down, all times the display's scale).
