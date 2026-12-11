# Windows deviations

Every place the Windows build of the Rust port does something the macOS app does not, on purpose, one line each, for the
maintainer to approve (spec #64, "Deviations document"). Kinds: **convention** (Windows does it differently and the app
follows Windows), **platform** (macOS has it and Windows has no equivalent), **untested** (written, never run on real
Windows hardware before the acceptance pass).

| Area | Kind | macOS | Windows | Since |
| --- | --- | --- | --- | --- |
| Typeface | convention | The system UI face, SF Pro (SF Mono for readouts), loaded from the system | The Windows UI face, Segoe UI Variable (the system monospace for readouts), loaded from the system; neither is bundled | F4 #68 |
