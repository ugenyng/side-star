<p align="center">
  <img src="docs/images/icon.png" width="128" alt="Side Star icon: a lime star with eyes">
</p>

<h1 align="center">Side Star</h1>

<p align="center">
  <b>One inbox at the edge of your Mac screen for all your coding agents.</b><br>
  See who is working, who is done and who needs you, and answer without leaving what you are doing.
</p>

<p align="center">
  <img alt="macOS 13+" src="https://img.shields.io/badge/macOS-13%2B-085541">
  <img alt="MIT licence" src="https://img.shields.io/badge/licence-MIT-9dbf1e">
  <img alt="Built with Tauri 2" src="https://img.shields.io/badge/Tauri-2-2a2a2d">
</p>

Side Star is a small macOS app that lives at the edge of your screen and watches the coding agents you run, such as Claude Code and Codex. When one of them needs a permission or a decision, a card opens and you answer it with one key, without hunting for the right terminal. There is no account and no server of its own: it works with the agents already on your Mac.

![A permission request from an agent, answered from the card](docs/images/permission.png)

## What it does

- **Watches every agent.** A small tab at the screen edge shows a dot for each one: working, finished or waiting for you.
- **Brings questions to you.** A permission request or a multiple-choice question opens a card. Press `1` to `9`, or type your own answer, and it goes back to that agent.
- **Lets you undo.** An answer waits two seconds before it is sent. `Esc` takes it back.
- **Sends new work.** Double-tap `⌥ Option`, write a request, pick an agent. Add a screenshot of any part of the screen with **Point at it**.
- **Stays out of the way.** It is a thin tab until you need it, follows your mouse between displays and has four themes.

![The tab at rest on the left, the open panel on the right](docs/images/panel.png)

| A question with choices | Finished work |
| --- | --- |
| ![A multiple-choice question card](docs/images/question.png) | ![A card with an agent's final message](docs/images/done.png) |

![Settings, Agents page](docs/images/settings.png)

## Which agents

| Source | See status | Answer from the card | What it needs |
| --- | :---: | :---: | --- |
| Claude Code and Codex, any terminal or editor | ✓ | ✓ | Press **Connect** in Settings → Agents |
| Agents inside [herdr](https://github.com/ogulcancelik/herdr) | ✓ | ✓ | `brew install herdr` |
| OpenMausBot chats | ✓ | ✓ | Pair once in Settings → Agents |
| OpenBot agents | ✓ | — | OpenBot on the same Mac |
| Grok Bot | ✓ | — | The app on the same Mac |
| Muse | ✓ | — | The app on the same Mac |

## Install

You need macOS 13 or newer on a Mac with Apple silicon (M1 or later). On an Intel Mac, [build it yourself](#build-it-yourself).

1. Download **`Side-Star-0.3.0-arm64.dmg`** from the [latest release](https://github.com/ugenyng/side-star/releases/latest).
2. Open it and drag **Side Star** to Applications.
3. Start it from there. The app is not notarised by Apple, so macOS blocks the first launch: open System Settings → Privacy & Security, scroll down and press **Open Anyway**.

### Build it yourself

**You need** macOS 13 or newer and these tools:

| Tool | How to get it | Check |
| --- | --- | --- |
| Apple's command line tools | `xcode-select --install` | `xcode-select -p` |
| Node.js 22.12 or newer | [nodejs.org](https://nodejs.org) or `brew install node` | `node -v` |
| Rust, current stable | [rustup.rs](https://rustup.rs), then open a new terminal window | `cargo -V` |

**Build and open it:**

```bash
git clone https://github.com/ugenyng/side-star.git
cd side-star
npm install
npm run build
open apps/desktop/src-tauri/target/release/bundle/dmg/*.dmg
```

The first build downloads about 250 MB and takes a few minutes (2 min 20 s on an M3 Pro). It uses about 1.2 GB of disk space; you can delete the folder once the app is installed.

Drag **Side Star** to Applications and start it from there. If you copy your build to another Mac, macOS blocks the first launch there too, see step 3 above.

## First launch

1. A thin tab with a star appears at the edge of the screen and Settings opens on the **Agents** page. The app has no Dock icon; it is also in the menu bar.
2. Press **Connect**. This adds Side Star to the settings of Claude Code and Codex, see [Privacy](#privacy).
3. Start a new Claude Code or Codex session. Sessions that were already running need a restart. Codex may ask you to review and trust the new hooks: accept, or it will not run them.
4. When an agent asks for something, its card opens. Until then the Inbox is empty. Claude Code in auto mode approves most steps itself; press `Shift+Tab` in Claude Code to switch to a mode that asks.

macOS asks for Screen Recording permission the first time you use **Point at it**, and for notifications when the first banner is sent. To open Settings again, click **…** in the toolbar.

Only want to look around? `npm run desktop:web` shows the interface with sample agents at <http://localhost:1420> and needs no Rust.

## Use

| Key | Action |
| --- | --- |
| `⌃⌥Space` | Open or close the Inbox (can be changed in Settings) |
| `1` to `9` | Choose an answer |
| `Esc` | Take back an answer within two seconds, or close the card |
| `J` / `K` or arrows | Next or previous card |
| `R` | Reply in your own words |
| `S` | Stop the agent (herdr and OpenMausBot) |
| `E` | Clear the card |
| Double-tap `⌥` | Talk: send a request to an agent |

On a trackpad, swipe with two fingers: up or down on a card to switch, towards the edge to fold the toolbar.

Your own words on a permission card mean "no, do this instead". On a finished Claude Code or Codex session outside herdr, a reply closes that session and continues the same conversation in herdr, so this needs herdr installed.

## Privacy

There is no account, no analytics and no server of its own.

- **Hooks.** With your click, Side Star adds entries to `~/.claude/settings.json` and `~/.codex/hooks.json`. It keeps a one-time backup next to each file and never touches other hooks. **Disconnect** removes only its own entries.
- **Events.** Hooks write what the agents report, including prompts and commands, to `~/.side-star/events.jsonl`. Only your user can read the folder, and the file is trimmed when it grows past 8 MB.
- **Other apps.** Chats from OpenMausBot, OpenBot and Grok Bot are read from their local files. Answers to OpenMausBot go to its server on your Mac.
- **Network.** The one outside request is optional: with **Usage limits** on (off by default), the app reads Claude Code's sign-in from Keychain and asks `api.anthropic.com` for your limits.
- **Screenshots.** They are saved in a temporary folder for the agent to read, and removed after a day.

## Limits

- macOS only. Developed and tested on Apple silicon; Intel is untested.
- Grok Bot, Muse and OpenBot offer no public interface for this, so their status is read from local data or guessed from activity. An update of those apps can break it.
- Agents in herdr are read from their terminal screen. A new menu design in Claude Code or Codex may need an update here.
- Codex terminals share one background process. With two of them open in the same folder, Side Star cannot tell which one to continue, so reply to finished work in the terminal.
- Cards are in English. Settings are also in Russian and Ukrainian.

## Remove

Press **Disconnect** in Settings → Agents first, then quit the app, move it to the Bin and delete these folders, if they exist: `~/.side-star`, `~/Library/Application Support/Side Star`, `~/Library/WebKit/io.github.ugenyng.side-star` and `~/Library/Caches/io.github.ugenyng.side-star`.

## Develop

```bash
npm run dev           # the app with live reload
npm run desktop:web   # the interface in a browser with sample data
npm test              # builds the interface, then runs the Rust tests
```

| Path | What is there |
| --- | --- |
| `apps/desktop/src` | The interface: React and TypeScript |
| `apps/desktop/src-tauri/src/hooks.rs` | Claude Code and Codex hooks |
| `apps/desktop/src-tauri/src/herdr.rs`, `screen.rs` | herdr bridge and terminal menu parser |
| `apps/desktop/src-tauri/src/omb.rs` | OpenMausBot bridge |
| `packages/shared` | Types shared by both sides |
| `docs/images` | Pictures for this page |
| `.github/workflows` | Automatic build and tests |

Hooks can be turned on only in a built app, not with `npm run dev`.

## History

Side Star has been in development since October 2026. The public repository starts from a clean copy made in December 2026, so earlier commits are not here.

## Licence

[MIT](LICENSE) © 2026 [Yevhenii Zubov](https://lucianforseti.vercel.app). Icons and libraries by others are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

An independent project, not affiliated with or endorsed by Anthropic, OpenAI, xAI or the makers of the other apps named here. Their names belong to their owners.
