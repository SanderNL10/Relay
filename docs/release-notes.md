### Simple
- **29 languages:** Added a searchable language dropdown with country flags in **Settings → General**.
- **Full-app translation:** Every tab, button, floating bar widget, tray menu, dialog, and toast translates immediately into 29 major languages with zero external i18n libraries.

### Advanced
- **Searchable language picker:** Filter by English name, native name, language code, country alias, or flag emoji, with crisp pure-Rust 40×28 RGBA flag icons for Windows compatibility.
- **29 embedded catalogs:** `en`, `zh-CN`, `zh-TW`, `ru`, `de`, `pl`, `es`, `fr`, `it`, `pt`, `ja`, `ko`, `nl`, `uk`, `cs`, `bg`, `hu`, `el`, `ro`, `sv`, `da`, `no`, `fi`, `tr`, `ar`, `hi`, `vi`, `th`, `id` (361 keys each, validated with English fallback).
- **Per-language native fonts:** Switches `default-font-family` dynamically to native Windows UI fonts (`Microsoft YaHei UI`, `Microsoft JhengHei UI`, `Yu Gothic UI`, `Malgun Gothic`, `Nirmala UI`, `Leelawadee UI`, `Segoe UI`) so all scripts render without missing glyphs.
- **Saved preference & UI polish:** Persists `language` in `config_rs.json`, capitalizes the Floating Bar `Clicks` chip dynamically, and uses `min-width` on `Clear`/`Refresh` buttons so longer translations never truncate.
