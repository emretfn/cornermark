# URL action parses

`parses.json` lists `cornermark://` links and the release build's parse, with the default timer at 5 seconds.
`result` is `{"ok": action}` or `{"error": error}`. Actions and errors are Swift enums written as
`{"case": name, ...}`: a labelled payload keeps its labels and a single unlabelled one is `value`.
Links that name a file use paths that do not exist; the success path for `open` and `edit-recording`
depends on the file system and is covered by the Rust tests themselves.
