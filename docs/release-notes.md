### Simple
- **Plugins are real downloads now:** Relay comes without any plugins inside. Pick what you want under **Plugins** and Relay downloads it. You need internet to install; after that plugins work offline.
- **A page for every plugin:** See what a plugin does, its version and size, and open its page and source code on GitHub.
- **Updating keeps your settings:** Updating or reinstalling a plugin no longer resets it. When you remove one, you choose to keep or delete its data.
- **Live themes use about half the CPU:** Same frame rate, sharper picture.
- **Cozier themes:** Scenes are redrawn with more detail and a clear focal point: a snow cabin with chimney smoke, a lighthouse, a stilt house in the rain, an autumn tree with a bench and lamp, a tent and campfire under the stars, a fireplace with a sleeping cat, a cherry branch, a neon skyline and jellyfish.
- **Frosted glass:** The background is blurred behind panels, so text is easy to read.
- **One look everywhere:** The theme also colors the mini bar, pop-ups, dialogs and the spot editor. Switching themes fades softly.
- **No more Static choice:** Themes are always live. Turn animations off in **Settings** and they stand still.
- **Tidier Themes page:** Bigger pictures and less clutter.
- **Better welcome screen:** The preview now looks like the real app, with icons.
- **Drag to reorder:** Drag macro steps into a new order. They wobble like a spring when animations are on.
- **Undo in the macro editor:** Deleted or changed the wrong step? Press **Undo** or Ctrl+Z.
- **Better recording:** Macros now record drags, scrolling, and the back and forward mouse buttons.
- **Safer Scheduler:** It no longer replaces the macro you have open, and it skips and tells you if a saved macro is gone or Relay is busy. Schedules also start when Relay starts.
- **Admin app warning:** Relay tells you when an app runs as administrator and Windows is blocking the clicks.
- **Keyboard and screen readers:** Most buttons now work with Tab, Enter and Space, and have names for screen readers.
- **More translated text:** Remaining English texts are translated in all 29 languages.

If you used plugins in v3.0.0, Relay downloads the new versions the first time you open v3.0.1 with internet.

### Advanced
- **Plugin code moved out of `Relay.exe`:** Screen Trigger, Floating Bar, Multi-Spot, Humanize, Themes and Scheduler are now real DLLs with plugin ABI v2 (`#[repr(C)]` service tables). The v3.0.0 DLLs were placeholders.
- **Settings screens stay in the app:** The plugins' settings screens are still part of `Relay.exe`. They stay hidden or do nothing until the plugin is installed.
- **Plugin files in the repo:** Source is in `plugins/<id>/`, ready-made x64 and ARM64 DLLs in `plugins/dist/`, and the list in `plugins/catalog-v2.json`. `plugins/build.ps1` builds all of it. `catalog.json` is unchanged for v3.0.0.
- **Install and update:** Downloads are checked with SHA-256 before the running version is unloaded, then swapped in with one rename. Settings and the on/off state carry over. Plugins made for the other processor type (x64 or ARM64) are replaced too. Installs are queued and can be cancelled. Plugins from v3.0.0 update by themselves at first start with internet.
- **Theme CPU use:** The window drawing loops were built for small size instead of speed (they are compiled inside `i-slint-backend-winit`, which had no speed setting). They are now built with `opt-level = 3`, and the plugin delivers frames at the exact window size, so showing one is a plain copy. Measured on the real app (Aurora, 100% scale, percent of one core): 26.6% in v3.0.0, 13.6% in v3.0.1.
- **Frosted glass and fades:** Panels show their own part of a blurred, tinted copy of the background. A new scene fades in over a few frames.
- **Scheduler:** Runs saved macros and mouse slots without touching the open document or config. Missing, empty and busy cases are skipped with a message.
- **Recorder and playback:** New `drag_to` field on click steps, wheel recording, X1/X2 buttons, and drag playback for normal and background clicking.
- **Admin check:** Compares the integrity level of the target window with Relay's.
- **Accessibility:** Slint's accessibility support is on, with roles, labels and actions on shared controls and a visible focus ring.
- **Build:** Dropped the `windows` and `image` crates from the app; they are only used by the plugins that need them.
