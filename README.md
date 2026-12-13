# Logbook

With several side projects, the code isn't the hard part. Remembering where you stopped is. Logbook is a desktop tray app that works out what you did from git, and has the coding agent you already use (Claude Code or Codex) write a "where I left off" note after each session: what you were doing, what is broken and what comes next. It also keeps you to 2 active projects at a time, and hands a bug you are stuck on to your agent with one hotkey. There is nothing to fill in and no server, and you only sign in with GitHub if you want to.

![The first page: the next step of the project, the work of the last 60 days, and what was done](docs/home.png)

![The plan of a project as a board, from ideas to done](docs/plan.png)

<p>
  <img src="docs/history.png" width="71%" alt="The history of a project: what you asked, what was done and what comes next">
  <img src="docs/narrow.png" width="27.3%" alt="The same app in a narrow window">
</p>

<sub>The projects in these pictures are made up.</sub>

**Status: 0.1, early.** It is built and used on Windows 11 with Claude Code. Codex was only tested with a stand-in. macOS and Linux should work, but there only the Claude app can be opened and not a terminal. Nobody has tried them yet.

## What it does

- Logbook opens on the project you worked on last, and each project has six tabs:
  - **Now**: the next step, and a button that starts the clock and opens your last chat in Claude. Below it, every session of the last 60 days is a stone, one stack per day. Point at one, or use the arrow keys, to see what you did.
  - **Plan**: ideas, planned features and everything that was built, as a list or a board you can drag cards on. Sort them into main features, cool to add, new parts and fixes, and write notes. Claude Code and Codex hear the names at the start of a session, so their reports move an item to Doing, To test or Done.
  - **History**: one card per AI session, with what you asked, what was done, whether it works, and your own notes and screenshots. Old Claude Code sessions are there too.
  - **Features**: everything that was built, sorted into broken, unfinished, to try yourself, and working.
  - **Screenshots**: all pictures of the project, oldest first.
  - **Details**: left-off notes, files, repos and recent commits, and where you rename, freeze or finish the project.
- Make the window narrow to keep it next to Claude. Every page adapts.
- The **Git** page has four tabs about all linked repos:
  - **Repositories**: what isn't committed, what isn't pushed, and which repos exist only on this computer.
  - **Not committed**: the changed files in each repo, and how long they have been waiting.
  - **History**: your commits, day by day. Click one to see the files it changed, or search for one.
  - **Branches**: branches, stashes and tags, with the ones you can delete or may have forgotten.
- Create a project and link its repos. Pick a repo, or a folder that contains repos up to two levels down.
- Your whole commit history is imported from all local branches. New commits show up within about 15 seconds.
- Work time comes from your commits and from when Claude Code worked for you, with nothing to start or stop. If you want exact times, press Start and Stop, in the window or the tray menu.
- After each session, the project gets a left-off note: what you were doing, what is broken, what to do next. You can edit it and add a line of your own.
- The Week page shows time per project, commits per day and how often you got stuck, compared with the same days of last week. Below that are your streak and a heatmap of the last 26 weeks. Hover a day, or use the arrow keys, for its time per project.
- Only 2 projects can be active at once (1 to 3, in Settings). To activate another one, you pick one to freeze, with a reason if you like. Frozen projects are still tracked, and you can mark a project as done.
- The Inbox collects screenshots, files and text. Drop files on the window, paste with Ctrl+V, or let Logbook watch a folder your phone syncs to. You can also just type an idea. It suggests a project for each item, and can put it in that project's plan. On a project's page, what you drop or paste goes straight to that project.
- **I'm stuck** takes your error and opens Claude Code or Codex in the repo, with your last note, commits and changed files already in the prompt. You can also copy that prompt for a chat app.
- **Goals** have a deadline and a checklist, and show how much you worked on their projects this week.
- Two hotkeys work in every program: `Ctrl+Shift+L` shows or hides the window, and `Ctrl+Shift+K` opens "I'm stuck". Change them or turn them off in Settings.
- `Ctrl+K` inside Logbook opens a list of everything you can do: open a project, start a session, go to a page.
- Export everything to one zip file and import it again, here or on another computer. The database is also backed up every day.
- Logbook can start with your computer, straight into the tray. That is off until you turn it on in Settings.
- Search finds words in your plans, left-off notes, features, inbox, commit messages and what you asked Claude Code.
- A tray icon with a menu. Left-clicking it shows or hides the window.
- Closing the window keeps Logbook running in the tray. Quit from the tray menu.
- Starting Logbook a second time brings the running window forward.
- Settings are checked and saved to a local SQLite database. Changing a tracking setting also updates past work time and the streak.

## Install

**Windows:** download the installer (the file that ends in `-setup.exe`) from the [latest release](https://github.com/Labidi0omar/logbook/releases/latest) and run it. It isn't signed, so Windows may warn you about an unknown publisher: click **More info**, then **Run anyway**.

**macOS and Linux, or from source:** build it yourself (about 10 minutes the first time):

1. Install [Node.js](https://nodejs.org) 22 or newer, [Rust](https://rustup.rs) (stable), and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.
2. In this folder, run:

   ```sh
   npm install
   npm run tauri build
   ```

3. Open the installer in `src-tauri/target/release/bundle`.

You also need repos on your computer. [Claude Code](https://claude.com/claude-code) or the Codex CLI is recommended but optional: without one, the notes are made from your commit messages.

## First steps

1. Create a project and link a repo, or a folder with several.
2. On the project's page, turn on **Let AI read this repo** if you want your agent to write the notes.
3. Keep committing. The rest happens by itself.

## How work time is counted

- Commits less than 90 minutes apart belong to one session. A session runs from 30 minutes before its first commit to its last commit.
- Time with Claude Code counts from your request until Claude is done, also without a commit. A pause of more than 15 minutes doesn't count. If Claude was at work just before the first commit, that start is used instead of the 30 minutes. Turn this off in Settings to count commits only.
- Claude Code deletes old sessions after a while. Their time counts only if Logbook read them before that.
- A day ends at 04:00, so late work counts for the day before. The streak is the number of days in a row with at least one commit, or 20 minutes of started time and time with Claude Code.
- Time between Start and Stop replaces everything else for that stretch, so nothing counts twice.
- A started session ends by itself when Logbook quits or the computer sleeps for more than 15 minutes.
- Only commits with your email count: the one in your git config, the ones on GitHub if you sign in there, and any you add in Settings.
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

## Sessions and features

Logbook reads the sessions Claude Code keeps on your computer, and makes a card for each one that worked in a linked repo: its title, what you asked, and which files it changed. A session that went on for several days gets a card per day. You can turn this off in Settings.

- **Continue this session** opens it again in the Claude app or a terminal.
- **Write a summary with AI** is for sessions that nobody wrote about. It sends what you and the AI wrote to your AI, but not the files.
- Claude Code deletes old sessions after a while. Their cards stay, but can't be continued or summarized anymore.

To have new work written down by itself, press **Connect Claude Code** on a project's History tab. Claude Code then gets a `log_work` tool, a skill and two hooks, in `skills/logbook` inside its settings folder. After each piece of work in a linked repo, it writes down the feature, its state and the next step. If it forgets, a hook reminds it once. **Disconnect** in Settings removes all of it.

- It works in sessions you start after connecting. The first time, Claude asks if it may use the tool.
- Codex gets the tool and the skill, but no reminder. This hasn't been tried with a real Codex yet.
- ChatGPT in the browser can't reach programs on your computer. Paste its summary as a note.
- If you work in a repo that Logbook doesn't know, Claude asks once whether to add it, and then does that with the `add_project` tool. If you say no, it doesn't ask about that repo again.
- Reports go through the `.logbook` folder in your home folder, and wait there while Logbook is closed.

**Find my projects**, on the Projects page, sets everything up at once. Logbook looks through your Claude Code chats for every folder you worked in, also those without git, and gives your AI a prompt about them. It shows you what it found, asks which ones to add, adds them, and fills in their history. Folders on a network or in WSL are left out.

**Fill in from the beginning**, on the History tab, does that for one project. It is for what happened before you had Logbook. It writes every old chat about the project to a file, and gives your AI a prompt to go through them, the commits and the code, and to report each feature on the day it was made. You can open it directly or copy the prompt. The files hold whole conversations. They are in `.logbook/catch-up`, and are deleted after a week when you use the button again. Only chats that Claude Code still has can be read in full.

### The Claude app or a terminal

Every button that opens Claude Code uses the Claude app if it is installed. The app asks whether it may use the folder, and fills in the prompt. You still press send. In Settings you can choose a terminal instead, which works on Windows only so far. Codex always opens in a terminal.

## The Git page

- **Commit**, **Push** and **Put on GitHub** open Claude Code or Codex in the repo, with the request already written. The request tells it to wait for your OK. Logbook itself never changes a repo.
- This page doesn't go online. What counts as pushed is what git knew after your last push or fetch.
- A remote that is only a folder doesn't count as an online copy.
- Pull requests, and repos that aren't on this computer, don't show up.

## GitHub sign-in

Optional, in Settings or on the first screen. You type a short code on GitHub, and Logbook gets your name and verified emails. Commits with any of those emails then count as yours, and **Push** and **Put on GitHub** tell your agent which account to use.

- Logbook asks only to read your profile and emails. It can't see private repos or change anything.
- GitHub's key is used once and not kept. **Sign out** deletes the name and emails.
- It isn't the sign-in that git uses for pushing. That stays with git and `gh`.

To build Logbook with this, it needs an id from GitHub, which is free:

1. Open [Register a new OAuth app](https://github.com/settings/applications/new). Any address works as homepage and callback.
2. Tick **Enable Device Flow** and register it.
3. Put the Client ID in `GITHUB_CLIENT_ID` in `src-tauri/src/config.rs`. It isn't secret. Don't make a client secret, Logbook doesn't need one.

To try the sign-in without GitHub, run a debug build with `LOGBOOK_GITHUB_STAND_IN` set to the address of a stand-in.

## The inbox

- Files are copied into Logbook's data folder, up to 100 MB each. The originals are never moved, changed or deleted.
- To use a watched folder, pick it in Settings. Only files that arrive after that are added, and subfolders are ignored. A new file shows up within about 10 seconds.
- A project is suggested if its name is in the file name, text or note, or if you were working on it when the item was added.
- Nothing in the inbox is ever sent to an AI.

## I'm stuck

Open it with the hotkey, from the tray menu, or on a project's page. Paste the error and pick where it goes:

- **Open in Claude Code** or **Open in Codex** starts a normal session, which asks you before it changes anything, as usual.
- **Copy prompt** puts the same text on your clipboard.

The box in the panel shows exactly what Logbook adds. It names your changed files but doesn't include their content. "Let AI read this repo" doesn't matter here, because you start the agent yourself.

Prompts for an agent are kept in the `stuck` folder inside your data folder, and deleted after a week. Logbook itself only counts how often you asked, at most once per project in 10 minutes.

## Goals

A goal has a title and, if you like, a deadline, a checklist and linked projects. Each checklist item can have its own due date. The Goals page shows the days left and how much is done, and turns red when something is late.

Work on the linked projects since Monday counts toward the goal. A project counts toward one goal at most.

If you build Logbook yourself, you can give it goals to start with: put one title per line in `src-tauri/first-goals.txt` before building. Git ignores that file. The goals are added once, so deleting one is final.

## What leaves your computer

Only these. The first six go to the AI provider you use, under your own account:

1. **Left-off notes**, for projects where you turned on "Let AI read this repo". See the table above for what is sent.
2. **I'm stuck**, when you open Claude Code or Codex from it: your text, the last note, commit messages and the names of changed files. The agent then reads what it needs, like in any session.
3. **Write a summary with AI**, when you press it on a session: its title, what you and the AI wrote, and the names of changed files and known features.
4. **Find my projects** and **Fill in from the beginning**, when you start the prompt: the old chats about those projects. The agent then reads the code and commits.
5. **Commit, Push and Put on GitHub**, when you press them on the Git page: a fixed request. The agent then reads what it needs, like in any session.
6. **The test button** in Settings, which sends one short fixed message.
7. **Sign in with GitHub**, when you press it: it asks GitHub for your name and emails, and sends nothing about your projects.

There is no telemetry, no update check and no Logbook account. Logbook itself only reads your repos and never changes them.

## Your data

Everything is stored in one folder on your computer. Settings shows where it is and opens it.

- **Export** makes one zip file with `logbook.json` and your inbox files. It isn't encrypted, and it holds commit messages, notes and paths, so be careful where you put it. An API key is never in it.
- **Import** replaces everything with what is in such a file, after asking you, and restarts Logbook. What you had is first saved in the `backups` folder, and the last 3 of those are kept. Importing one brings everything back.
- **Backups** of the database are made once a day, and the last 7 are kept. They don't include inbox files. **Restore…** in Settings brings one back, also when the database is damaged.
- Deleting a project removes it from Logbook only. Your repos and original files are never touched.

To move to another computer, export there and import here. If your repos are in another place now, link them there on each project's page, then unlink the old place. Your history is read again from the repo.

## How it works

- `src-tauri/src`: the Rust side. `git.rs` reads commits, `repos.rs` the state of each repo, `sessions.rs` and `days.rs` work out time and streaks, `scanner.rs` runs it all in the background, `timers.rs` holds started sessions, `status.rs` keeps to the active limit, `cards.rs` and `summarizer.rs` make the left-off notes, `ai/` talks to the providers, `inbox.rs` and `inbox_watch.rs` collect files and notes, `search.rs` searches, `entries.rs` keeps features and notes, `chats.rs` reads Claude Code's sessions, `github.rs` signs in with GitHub, `story.rs` puts a project's history together, `agent.rs` is the part an AI starts, `bridge.rs` takes its reports, `connect.rs` connects Claude Code and Codex, `stuck.rs` and `terminal.rs` hand a problem to an agent, `hotkeys.rs` holds the hotkeys, `goals.rs` the goals, `transfer.rs` exports and imports, `backup.rs` makes the daily copy, `home.rs` feeds the first page, `history.rs` the heatmap, the week view and the git history, and `config.rs` holds every default.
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
- Cards for old Codex sessions
- Opening a terminal on macOS and Linux

## License

[MIT](LICENSE). See [CONTRIBUTING.md](CONTRIBUTING.md) if you want to help. The fonts, Schibsted Grotesk and Atkinson Hyperlegible Mono, are under the [SIL Open Font License](public/licenses).
