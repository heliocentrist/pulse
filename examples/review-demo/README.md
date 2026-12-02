# Generated review fixture

This is a fictional review of the included Studio prototype. The narration, Q&A,
brief and report are authored examples; screenshots come from the local example
HTML. They are not a real user's recording or a claimed model output.

From the repository root, `./demo.ps1` copies the fixture into ignored `.pulse/`
storage and opens it in Pulse's visual-preview mode. No microphone, capture worker
or remote model connection is started by the report demo. The preview is for
viewing and interaction checks; it does not test transcription or inference.

`./demo.ps1 -View Companion` opens the floating surface. Its microphone button
changes only preview state. Stop/New review should not be used to begin a real
review from this fixture; close the preview and use `./start.ps1` for live use.

The guided-review prototype has a related runnable example under
`prototypes/guided-review/examples/guided-demo/`.
