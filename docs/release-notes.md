### Simple
- **Easier macros:** steps read like plain sentences (Press E, Click at, Wait after) and every button says what it does
- **Cleaner screens:** the Floating bar switch and emergency stop moved to Settings; new macros run once unless you pick repeat
- **Live speed:** a clicks/s graph of the current run on the clicker tab
- **Tidier Settings:** grouped into Safety, Window and Feel
- **Saved macros:** every saved macro has an Open button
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
