# Tokens Monitor

Shows how much of your Claude plan limits you have used, always in sight:

- **macOS:** both percentages as text in the menu bar, the 5-hour session first, then the week.
- **Windows:** an icon in the taskbar with the session percentage as a number and the week as a bar below it.

Click the icon to see every limit and the time until it resets. A vertical line on each bar marks the even pace: where usage should be now to reach exactly 100% at the reset.

Windows may hide a new icon behind the taskbar arrow. Drag it onto the taskbar once to keep it visible.

## Requirements

- a Claude subscription;
- Claude Desktop, or a standalone install of [Claude Code](https://code.claude.com/docs/en/setup).

Claude Desktop does not share its sign-in with other apps, so click "Sign in with browser" on the first launch. The sign-in happens on Anthropic's site.

## How it works

Claude Desktop ships with its own copy of Claude Code. Every 2 minutes the app finds that copy, runs `claude -p "/usage"` and reads the limits report. This uses no tokens. The app never reads or stores credentials: the sign-in stays inside Claude Code.

After an error, the pause between attempts grows up to 30 minutes, and the last known numbers stay, marked with ⚠ on macOS and a grey icon on Windows.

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
