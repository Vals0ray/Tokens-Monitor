# Tokens Monitor

Shows how much of your Claude plan limits you have used, right in the macOS menu bar: the 5-hour session first, then the week. Click the icon to see every limit and the time until it resets. A vertical line on each bar marks the even pace: where usage should be now to reach exactly 100% at the reset.

The popup also shows:

- the three sessions that used the most over the last 7 days, as shares of the usage from this computer;
- the holiday 2x offer while its [published dates](https://support.claude.com/en/articles/19096155-holiday-2026-usage-promotion) last;
- a link to the usage page on claude.ai, where available limit resets are listed. Claude Code does not report them to other apps.

The same code builds for Windows, but the number in the taskbar icon is not there yet: for now the percentages are in the tooltip and the popup.

## Requirements

- a Claude subscription;
- Claude Desktop, or a standalone install of [Claude Code](https://code.claude.com/docs/en/setup).

Claude Desktop does not share its sign-in with other apps, so click "Sign in with browser" on the first launch. The sign-in happens on Anthropic's site.

## How it works

Claude Desktop ships with its own copy of Claude Code. Every 2 minutes the app finds that copy, runs `claude -p "/usage"` and reads the limits report. This uses no tokens. The app never reads or stores credentials: the sign-in stays inside Claude Code. Session titles come from Claude Desktop's local files and never leave the computer.

After an error, the pause between attempts grows up to 30 minutes, and the menu bar keeps the last known numbers marked with ⚠.

If `claude` is installed in an unusual place, set `TOKENS_MONITOR_CLAUDE` to its full path.

## Building

You need Rust, Node.js and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```bash
npm ci
npm run dev     # run for development
npm run build   # app in src-tauri/target/release/bundle
cargo test --manifest-path src-tauri/Cargo.toml
```

Builds are not signed with a developer certificate, so the system warns about that on the first launch.
