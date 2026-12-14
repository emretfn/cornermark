# Rendered documents

For each case: `<name>.document.json` is the Swift `Document` as the app encodes it (CGRect is
`[[x, y], [width, height]]`, geometry in source pixels, y down), and `<name>.png` is `Renderer.render`'s
output. Asset ids in a document name files in `inputs/` (`inputs/<id>.png`).
Text goes through Core Text with the Mac's system fonts, so text cases need a looser pixel tolerance than
shapes; blur and pixelate are deterministic for a given seed.
