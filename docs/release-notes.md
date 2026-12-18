v2.5.3 gives Relay a modern rounded cursor icon on a solid black background across the app, taskbar, and repository. Everything from v2.5.2 is still here.

### New in v2.5.3
- **Modern cursor icon:** replaced the old pointer with a sleek, rounded white cursor on a solid black background
- **All icon assets updated:** `relay.ico` (16, 24, 32, 48, 64, 256 px), `relay_icon.png` (256 px), `logo.svg`, and `social-preview.svg`

### From v2.5.2
- **Shorter name and new description:** the GitHub and SourceForge pages now say Relay Auto Clicker and explain what the app does

### From v2.5.1

### Simple
- **Easier macros:** steps read like plain sentences (Press E, Click at, Wait after) and every button says what it does
- **Cleaner screens:** no more stop hint in the footers; new macros run once unless you pick repeat
- **Name your clicks:** give a click step a name like Buy and it shows as Click "Buy" instead of coordinates
- **Clear repeat choices:** repeat a macro a number of times, for some seconds, or until you stop it with the Play key
- **Saved macros:** each saved macro has an Open button and shows which key plays it
- **Tidier Settings:** grouped into Safety, Window and Feel; the Floating bar switch moved here
- **Version in the sidebar:** the bottom-left corner shows which Relay you run
- **Faster and lighter:** quicker redraws, fewer wake-ups while Relay sits in the tray, and no hitch on the first sound
- **Spot select overlay:** picking spots dims the screen corners and shows a clear banner, so you always know you are in select mode
- **Place many spots at once:** multi-spot, one-spot and macro clicks stay in select mode until you press Enter, Esc or right-click
- **Simpler macro builder:** add click spots in a row; fine-tuning hides behind More and Advanced
- **Effects and sounds:** soft animations plus start, stop and pick sounds; turn either off in Settings
- **Easier to read:** bigger, brighter text and fewer helper lines across every tab
- **Neutral dark theme:** a pure neutral grey instead of the blue-grey, calmer for long sessions

### Advanced
- **Speed build:** release builds use opt-level 3 instead of size-optimized code, so the software renderer and text layout run faster
- **Idle wake-ups:** the UI timer drops from 40 to 10 ticks a second while the window is hidden and nothing runs
- **Sound warm-up:** UI sounds are synthesized on a background thread at startup
- **Local releases:** releases are built and checked locally and uploaded with their SHA-256; no cloud compile
- **Pick overlay:** layered full-screen window with corner vignette, numbered spot markers and an anti-aliased banner; it swallows picks so nothing below gets clicked
- **Continuous picking:** one pick session places any number of spots; editing a single step still closes after one pick
- **UI sounds:** synthesized in memory and played async; never played per click of the clicker
- **Effects switch:** every animation reads its duration from one setting, so off means instant
- **Faster builds:** new `release-fast` profile (thin LTO, parallel codegen) for tests; shipped builds keep full LTO
- **Status indicator removed:** the sidebar Ready/Clicking label is gone; the floating bar keeps its live status
