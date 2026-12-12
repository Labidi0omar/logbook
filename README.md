# Logbook

With several side projects, the code isn't the hard part. Remembering where you stopped is. Logbook is a desktop tray app that works out what you did from git, and has the coding agent you already use (Claude Code or Codex) write a "where I left off" note after each session: what you were doing, what is broken and what comes next. It also keeps you to 2 active projects at a time, and hands a bug you are stuck on to your agent with one hotkey. There is nothing to fill in, no account and no server.

<!-- SCREENSHOT 1: the Dashboard, with the heatmap. Use made-up projects. -->
<!-- SCREENSHOT 2: a project's page with its left-off note. Use made-up projects. -->

**Status: 0.1, early.** It is built and tested on Windows 11, so far with stand-ins for Claude Code and Codex instead of real sessions. macOS and Linux should work, except for opening an agent from "I'm stuck", but nobody has tried them yet.

## What it does

- Create a project and link its repos. Pick a repo, or a folder that contains repos up to two levels down.
- Your whole commit history is imported from all local branches. New commits show up within about 15 seconds.
- Work time is worked out from commit times, with nothing to start or stop. If you want exact times, press Start and Stop, in the window or the tray menu.
- After each session, the project gets a left-off note: what you were doing, what is broken, what to do next. You can edit it and add a line of your own.
- The Dashboard shows your streak, today's work, your active projects, and a heatmap of the last 26 weeks. Hover a day, or use the arrow keys, for its time per project.
- The Week page shows time per project, commits per day and how often you got stuck, compared with the same days of last week.
- Only 2 projects can be active at once (1 to 3, in Settings). To activate another one, you pick one to freeze, with a reason if you like. Frozen projects are still tracked, and you can mark a project as done.
- The Inbox collects screenshots, files and text. Drop files on the window, paste with Ctrl+V, or let Logbook watch a folder your phone syncs to. It suggests a project for each item. On a project's page, what you drop or paste goes straight to that project.
- **I'm stuck** takes your error and opens Claude Code or Codex in the repo, with your last note, commits and changed files already in the prompt. You can also copy that prompt for a chat app.
- **Goals** have a deadline and a checklist, and show how much you worked on their projects this week.
- Two hotkeys work in every program: `Ctrl+Shift+L` shows or hides the window, and `Ctrl+Shift+K` opens "I'm stuck". Change them or turn them off in Settings.
- `Ctrl+K` inside Logbook opens a list of everything you can do: open a project, start a session, go to a page.
- Export everything to one zip file and import it again, here or on another computer. The database is also backed up every day.
- Logbook can start with your computer, straight into the tray. That is off until you turn it on in Settings.
- Search finds words in your left-off notes, inbox and commit messages.
- Each project has its own page with recent work and commits.
- A tray icon with a menu. Left-clicking it shows or hides the window.
- Closing the window keeps Logbook running in the tray. Quit from the tray menu.
- Starting Logbook a second time brings the running window forward.
- Settings are checked and saved to a local SQLite database. Changing a tracking setting also updates past work time and the streak.

## Install

There is no download yet. Build it yourself (about 10 minutes the first time):

1. Install [Node.js](https://nodejs.org) 22 or newer, [Rust](https://rustup.rs) (stable), and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.
2. In this folder, run:

   ```sh
   npm install
   npm run tauri build
   ```

3. Open the installer in `src-tauri/target/release/bundle`.

The installer isn't signed, so Windows may warn you about an unknown publisher.

You also need repos on your computer. [Claude Code](https://claude.com/claude-code) or the Codex CLI is recommended but optional: without one, the notes are made from your commit messages.

## First steps

1. Create a project and link a repo, or a folder with several.
2. On the project's page, turn on **Let AI read this repo** if you want your agent to write the notes.
3. Keep committing. The rest happens by itself.

## How work time is counted

- Commits less than 90 minutes apart belong to one session. A session runs from 30 minutes before its first commit to its last commit.
- A day ends at 04:00, so late work counts for the day before. The streak is the number of days in a row with at least one commit or 20 minutes of started time.
- Time between Start and Stop replaces what the commits suggest for that stretch, so nothing counts twice.
- A started session ends by itself when Logbook quits or the computer sleeps for more than 15 minutes.
- Only commits with your email count: the one in your git config, plus any you add in Settings.
- Merge commits never count. Commits that match an ignore pattern don't either.
- Time spent on two projects at once counts for both, but only once in the day's total.

The numbers above are defaults you can change in Settings.

## Left-off notes and AI

Without AI, a note is made from your commit messages and uncommitted files. To have an AI write it, turn on **Let AI read this repo** on the project's page. It is off for every project until you do.

| Provider | What you need | What it gets |
|---|---|---|
| Claude Code | `claude` installed and signed in | Commits and changes of the session, and it can open any file in the repo folder |
| Codex | `codex` installed and signed in | The same |
| Custom endpoint | An OpenAI-compatible address and model, for example a local Ollama | Commit messages, file names and uncommitted changes |

- Everything in that table goes to the provider under your own account, and counts towards your usage there.
- The agents are started in read-only mode. Logbook also compares the repo before and after each call. If anything changed, that provider is turned off and a warning shows until you turn it back on in Settings.
- A failed call is not repeated by itself. The note says what went wrong and has a **Try again** button. Settings keeps the output of the last 20 failed calls.
- The key for a custom endpoint is stored in your system's keychain.

## The inbox

- Files are copied into Logbook's data folder, up to 100 MB each. The originals are never moved, changed or deleted.
- To use a watched folder, pick it in Settings. Only files that arrive after that are added, and subfolders are ignored. A new file shows up within about 10 seconds.
- A project is suggested if its name is in the file name, text or note, or if you were working on it when the item was added.
- Nothing in the inbox is ever sent to an AI.

## I'm stuck

Open it with the hotkey, from the tray menu, or on a project's page. Paste the error and pick where it goes:

- **Open in Claude Code** or **Open in Codex** starts a normal session in a new terminal window. It asks you before it changes anything, as usual. This works on Windows only so far.
- **Copy prompt** puts the same text on your clipboard.

The box in the panel shows exactly what Logbook adds. It names your changed files but doesn't include their content. "Let AI read this repo" doesn't matter here, because you start the agent yourself.

Prompts for an agent are kept in the `stuck` folder inside your data folder, and deleted after a week. Logbook itself only counts how often you asked, at most once per project in 10 minutes.

## Goals

A goal has a title and, if you like, a deadline, a checklist and linked projects. Each checklist item can have its own due date. The dashboard shows the days left and how much is done, and turns amber when something is late.

Work on the linked projects since Monday counts toward the goal. A project counts toward one goal at most.

If you build Logbook yourself, you can give it goals to start with: put one title per line in `src-tauri/first-goals.txt` before building. Git ignores that file. The goals are added once, so deleting one is final.

## What leaves your computer

Only these, and only to the AI provider you use, under your own account:

1. **Left-off notes**, for projects where you turned on "Let AI read this repo". See the table above for what is sent.
2. **I'm stuck**, when you open Claude Code or Codex from it: your text, the last note, commit messages and the names of changed files. The agent then reads what it needs, like in any session.
3. **The test button** in Settings, which sends one short fixed message.

There is no telemetry, no update check and no account. Logbook itself only reads your repos and never changes them.

## Your data

Everything is stored in one folder on your computer. Settings shows where it is and opens it.

- **Export** makes one zip file with `logbook.json` and your inbox files. It isn't encrypted, and it holds commit messages, notes and paths, so be careful where you put it. An API key is never in it.
- **Import** replaces everything with what is in such a file, after asking you, and restarts Logbook. What you had is first saved in the `backups` folder, and the last 3 of those are kept. Importing one brings everything back.
- **Backups** of the database are made once a day, and the last 7 are kept. They don't include inbox files. **Restore…** in Settings brings one back, also when the database is damaged.
- Deleting a project removes it from Logbook only. Your repos and original files are never touched.

To move to another computer, export there and import here. If your repos are in another place now, link them there on each project's page, then unlink the old place. Your history is read again from the repo.

## How it works

- `src-tauri/src`: the Rust side. `git.rs` reads repos, `sessions.rs` and `days.rs` work out time and streaks, `scanner.rs` runs it all in the background, `timers.rs` holds started sessions, `status.rs` keeps to the active limit, `cards.rs` and `summarizer.rs` make the left-off notes, `ai/` talks to the providers, `inbox.rs` and `inbox_watch.rs` collect files and notes, `search.rs` searches, `stuck.rs` and `terminal.rs` hand a problem to an agent, `hotkeys.rs` holds the hotkeys, `goals.rs` the goals, `transfer.rs` exports and imports, `backup.rs` makes the daily copy, `history.rs` feeds the heatmap and the week view, and `config.rs` holds every default.
- `src-tauri/migrations`: versioned SQL, applied at startup.
- `src`: the React UI. Only `src/lib/api.ts` talks to Rust.

The reasons behind it are in [DECISIONS.md](DECISIONS.md).

## Develop

```sh
npm install
npm run tauri dev
```

| Command | What it does |
|---|---|
| `npm run tauri build` | Builds the app and its installers into `src-tauri/target/release` |
| `npm test` | Runs the Rust tests. In a fresh copy, run `npm run build` once before |
| `npm run bindings` | Regenerates `src/bindings` after a shared Rust type changes |

To keep your real data apart while developing, set `LOGBOOK_DATA_DIR` to another folder. Only one Logbook runs at a time, so quit the installed one first.

## Later

Ideas that aren't built:

- An Android share target, so a phone can send things to the inbox directly
- Sorting the inbox with AI
- A written summary of the week
- Importing Claude chats into a project's notes
- Opening an agent from "I'm stuck" on macOS and Linux

## License

[MIT](LICENSE). See [CONTRIBUTING.md](CONTRIBUTING.md) if you want to help.
