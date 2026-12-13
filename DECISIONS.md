# Decisions

One line each: the decision, then why.

## Phase 1: skeleton

- **Each phase adds only its own tables.** A table nobody uses yet would likely need changing before it is used.
- **The schema version is SQLite's `user_version`.** It needs no extra table or migration crate.
- **Settings are one row per key, with a JSON value.** A single damaged value falls back to its default without losing the rest.
- **Session gap and lead-in are defaults in `config.rs` and can be changed in Settings.** The spec asks for both.
- **If the database can't be opened, the window still opens and shows why.** Nothing is deleted or recreated automatically, so the data can still be rescued.
- **Data from a newer Logbook is refused.** Writing to a schema this version doesn't know could damage it.
- **The theme is set on the native window and CSS follows it with `light-dark()`.** The page then needs no theme state of its own and doesn't flash at startup.
- **Only one Logbook runs at a time.** Two would show two tray icons and scan the same repos twice.
- **If the tray icon can't be created, closing the window quits the app.** Otherwise a hidden window could never be reached again.
- **`LOGBOOK_DATA_DIR` overrides the data folder.** Development and testing then never touch real data.
- **TypeScript types are generated with `ts-rs` and committed.** The UI builds without running Rust first.
- **CSS modules and no router library.** Six pages with no URLs need neither Tailwind nor routing.

## Phase 2: projects and git tracking

- **Branches are watched by checking file times every 3 seconds, not with system notifications.** On Windows those kept the repo folder open, and the user couldn't rename or move it while Logbook ran.
- **A changed repo is read 10 seconds after the first change, not the last.** A busy repo can't postpone its scan forever.
- **Commits are dated by author time.** A rebase resets the commit time, which would move old work to today.
- **After an amend or rebase, the old copy of a commit is dropped if a commit with the same author time is still on a branch.** Otherwise it would count twice.
- **Commits from a deleted branch are kept.** The work did happen.
- **Merge commits are never stored, whatever their message.** They are always ignored, so there is nothing to look up later.
- **`repos.tips` replaces `last_head`.** All branches are read, so the last position of each one is needed.
- **`commits` has no `project_id`.** The repo already says which project it is, and two copies could disagree.
- **A commit found in two linked repos counts for the one read first.** Unlinking a repo makes the others read everything again, so shared commits aren't lost.
- **Sessions and daily numbers are rebuilt in full after a change.** With 5,000 commits that took about 10 ms, and nothing can drift out of step.
- **`daily_totals` is separate from `daily_stats`.** Overlapping time on two projects must count once in the day's total.
- **A streak survives until the end of today.** A day without work yet isn't a missed day.
- **Weeks start on Monday.**
- **An import is spread over the CPU cores.** Comparing files is the slow part; 5,000 commits took 9.7 s on one core in a debug build.
- **`git2` is built without network support.** Logbook never contacts a remote.
- **The release build uses thin instead of full link-time optimization.** The full version took 10 minutes to build.

## Phase 3: dashboard

- **The dashboard shows the 3 projects with the latest commits.** Projects have no active status until phase 5, which then replaces this.
- **Project cards show the last commit message.** It is the best hint of where you stopped until left-off notes exist (phase 4).
- **What isn't built yet is named in one line at the bottom of a page.** There are no disabled buttons or empty sections.
- **The week is compared with the same days of last week, not all of it.** On a Tuesday, a comparison with seven full days always looks like a drop.
- **Heatmap shades have fixed limits: under 1 h, 1–2 h, 2–4 h, 4 h or more.** Shades relative to your own best day would change past days, and the limits can be read in the legend.
- **Bars use the accent color, with the project color as a dot.** The spec wants project colors only as small markers.
- **The charts are plain HTML and CSS.** They are two bar charts and a grid, so a chart library would only add size.
- **Streak and today's numbers moved from the Projects page to the Dashboard.** One place is enough.

## Phase 4: sessions and left-off notes

### Sessions

- **Started sessions are stored in `timers`, apart from `sessions`.** `sessions` is rebuilt from scratch after every change, so it can't hold anything the user made.
- **One session runs at a time.** Starting another project ends the first.
- **Time with Claude Code counts as work time.** Days of work without a commit showed as nothing. Each message and tool call in a session file has a time; they are joined unless 15 minutes pass in between, so a chat left open all day doesn't count as a day. It is on by default and can be turned off.
- **If Claude was at work before the first commit, the lead-in isn't added.** The lead-in is a guess, and the request has a real time.
- **Time with Claude Code and no commit gets no left-off card of its own.** There is nothing to write it from, and Claude reports its work itself.
- **A session under a minute is dropped.** It was a misclick.
- **A running session is marked as alive every minute, and ends at the last mark after 15 minutes of silence.** A night of sleep or a crash then doesn't count as work.
- **After an import, only the latest session of each project gets a note.** Hundreds of old notes would help nobody, and with AI they would cost money.
- **The tray menu lists the 3 latest projects plus the running one.** It is rebuilt only when that list changes, because replacing an open menu closes it.

### Notes

- **Every note goes through one background queue in the database.** Stop and Quit only add a row, so they never wait, and an unfinished note is written on the next start.
- **The plain note is written first and the AI replaces it.** There is something to read at once, and it stays if the AI fails.
- **An edited note is never overwritten, also not by an AI call that was already running.**
- **Your own line is a separate field.** It survives whatever happens to the other three.

### AI providers

- **Claude Code is started with:** `--print --output-format json --restricted --safe-mode --strict-mcp-config --disable-slash-commands --tools Read,Grep,Glob --permission-mode dontAsk --no-session-persistence`, plus `--model` if set. Checked against `--help` of version 2.1.341. A hook planted in a test repo didn't run with these flags.
- **Codex is started with:** `exec --sandbox read-only --ephemeral --ignore-user-config --ignore-rules --skip-git-repo-check --color never`, plus `--model` if set, and `-` to read the prompt from stdin. Checked against `--help` of version 0.177.3.
- **Claude gets no shell, so Logbook puts the commits and diffs in the prompt.** The spec wants the agent to run `git log` and `git diff` itself, but allowing only those by prefix isn't safe: `git log --output=file` writes a file.
- **`--bare` isn't used.** It doesn't work with a subscription login.
- **Untracked files are only named in the prompt.** A new file that isn't in `.gitignore` yet may hold a secret. An agent can still open it, and the consent text says so.
- **The safety check compares all branches, HEAD, and the size and time of every changed file.** `git status` alone misses a second change to a file that was already changed.
- **Your own edit during a call also trips the check.** Logbook can't tell the two apart, so the warning says so and names the files.
- **After a tripped check, no other provider is tried for that note.**
- **An AI works at most 120 seconds, then it and everything it started is ended.** The same happens on Quit.
- **The custom endpoint needs the same consent as the others.** Its address may be anywhere.
- **A test call runs in an empty folder.** No code is sent.
- **Only the output of the last 20 failed calls is kept.** It can contain code.

## Phase 5: active limit and freezing

- **The limit is enforced in Rust, not only in the UI.** Activating one project and freezing another is a single database step, so it can't be half done.
- **A new project starts out frozen when the limit is reached.** Someone adding ten old projects would otherwise have to freeze one each time. The form says so before you add it.
- **When older data is upgraded, the projects with the latest commits stay active and the rest are frozen.** Nothing is lost, and any of them can be activated again.
- **The limit can't be set below the number of active projects.** Settings says to freeze one first, so Logbook never picks one for you.
- **Only active projects can have a started session.** Otherwise Start would be a way around the limit. Freezing a project, or marking it as done, ends its running session.
- **The "worked on a frozen project" line counts only today's commits made after freezing.** Work from the morning isn't worth mentioning if you froze the project at noon.
- **Frozen and done projects still get left-off notes from new commits.** They are still tracked, and "Let AI read this repo" stays as you set it.
- **The reason is cleared when a project becomes active again.** It only explains the current freeze.
- **The dashboard and tray menu show active projects.** This replaces the 3 latest projects from phases 3 and 4.
- **The delete dialog already offers to freeze instead.** It was planned for phase 9, but needed only one button.

## Phase 6: inbox and search

### Inbox

- **Files can't be dropped on the tray icon.** The spec asks for it, but Tauri's tray icon has no drop events, and Windows doesn't offer them for tray icons. Dropping on the window, pasting and the watched folder all work.
- **On a project's page, dropped and pasted things go straight to that project.** Sorting them again in the inbox would be extra work.
- **Files already in a newly picked watched folder aren't added.** It may be a phone's whole photo history.
- **The watched folder is checked every 5 seconds, and a file is added once it looks the same twice.** System notifications miss files on network and cloud drives, and a half-synced file would be copied broken.
- **A watched file that changes later is added again as a new item.** The earlier version may already have a note.
- **Hidden files, unfinished downloads and empty files are skipped.**
- **The project is suggested by name first, and then by what you were working on at that time.** The spec asks only for the name, but a phone screenshot is usually called something like `Screenshot_1234`.
- **Deleting a project puts its items back in the inbox.** They may be the only copy left.
- **Files are shown in the file manager, never opened from Logbook.** Otherwise one click could start a program someone sent you.
- **Pictures are shown at full size, scaled down by the window, and only loaded when they scroll into view.** Separate thumbnails would need an image library.
- **If the clipboard holds both text and a picture, the text is added.** Spreadsheets offer a picture of every copied cell.
- **The window may read pictures only from the inbox folder.**

### Search

- **The search index has its own table, filled by database triggers.** No code path can forget to update it, and it doesn't depend on SQLite's internal row numbers, which can change when a database is copied.
- **The beginning of a word is enough, accents don't matter, and all words have to match.**
- **Results are grouped by kind with the newest first.** When looking for something you worked on, recent is usually right.
- **The search field is in the sidebar.** It is always in reach, and results replace the page until you clear it.

## Phase 7: stuck button and hotkeys

### I'm stuck

- **The prompt is saved to a file, and the agent is told to read it.** An error can hold quotes, line breaks and `%PATH%`, and a command line would change or cut them. It also keeps what the user typed out of every shell.
- **Claude Code gets `--add-dir` for the folder with the prompt.** Otherwise it would first ask whether it may read that file.
- **If Windows Terminal is missing, PowerShell runs a fixed command and gets the rest through environment variables.** A folder name can then never be run as code.
- **The agent opens even if "Let AI read this repo" is off.** That setting is about what Logbook does by itself. Here the user presses the button and sees the session.
- **No model is passed on.** It is the user's own session, so their own defaults apply. The models in Settings are for notes.
- **Claude Code opens in the Claude app if it is there.** Many people never use a terminal. The documented link `claude://code/new` takes a folder and a prompt, and the app asks before it uses the folder. `claude://resume` for old sessions isn't documented, but the app reads it (seen in version 19.9903). If it ever stops working, the terminal is still a setting.
- **Opening a terminal only works on Windows so far.** macOS and Linux need their own way to open a terminal, and it couldn't be tested. Copying the prompt works everywhere.
- **It counts when the prompt is opened or copied, and once per project in 10 minutes.** Opening the panel by accident, or copying and then opening an agent, shouldn't change the numbers.
- **The question itself isn't stored in the database.** Only its time and project are needed for the statistics.
- **The hotkey picks the project with the running session, then the open one, then the one with the latest commit.** It can be changed in the panel.
- **Closing the panel keeps the text until it is used or Logbook quits.**

### Hotkeys

- **A hotkey needs two of Ctrl, Alt, Shift and Win.** With one, it could take Ctrl+C away from every program.
- **New keys are tried before they are saved.** If another program has them, the old ones stay and Settings says so. If that happens at startup, Settings shows it too.
- **Hotkeys are off while new keys are being pressed in Settings.** Otherwise the current one would hide the window.
- **The hotkey brings a window that is behind others forward, and only hides it when it is in use.** The tray icon can't tell the difference, because clicking it takes the focus away.

## Phase 8: goals

- **The goals to start with come from a file that git ignores.** They are personal, and this repo will be public. `build.rs` puts them into the app, so a build without the file starts with no goals.
- **They are added once and remembered in the settings table.** Otherwise a deleted goal would come back at the next start.
- **A project counts toward one goal at most**, as in the data model of the brief. Linking it to another goal moves it, and the menu says where it is now.
- **Time on two linked projects at once counts once**, like in the day's total. The goal's time can therefore be less than the sum of its projects.
- **Deadlines end at midnight, not at the hour the day ends in Settings.** That hour is for late work sessions. An application form doesn't care about it.
- **A goal with everything checked off is never overdue.** One without a checklist is, once its deadline has passed.
- **Checklist items stay in the order they were added.** `goal_items.position` from the brief is left out until items can be moved.
- **A change sends only the field that changed.** Renaming an item and ticking it right after can't undo each other.
- **A date that is only half typed is put back when the field is left.** Emptying the field completely removes the date.
- **Deleting a goal asks first. Removing a checklist item doesn't**, because it is one line to type again.

## Phase 9: export, backups, startup and polish

### Export and import

- **An export is one zip file with a JSON file and the inbox files inside.** The brief has the JSON and a separate zip. One file is harder to lose half of.
- **Only what can't be worked out again is exported.** Sessions, daily numbers and the search index are rebuilt. A test fails when a new table is in neither list.
- **An import replaces everything.** Merging would need rules for every conflict, and the reason to import is a new computer or a repair.
- **The new database is built next to the old one and takes its place at the next start.** No background thread can then write into the wrong one, and a failed import changes nothing. That is why Logbook restarts.
- **An import starts from the tables as they were when the file was made, and then runs the newer migrations.** Files from older versions keep working without code of their own.
- **What an import replaces is first exported into the backups folder.** So it can be undone. The last 3 are kept.
- **Restoring a backup is the same as importing it.** It also works when the database is damaged, because the new one doesn't need the old one.
- **After repairing a damaged database, inbox files that the backup doesn't know come back as unsorted items.** They would otherwise be lost, since there was no export to save them in.
- **The import dialog warns about files from others.** An import also sets which AI may read which repo.

### Daily backup

- **It is made with SQLite's `VACUUM INTO`, checked, and only then renamed.** A damaged copy can't push out a good one.
- **Inbox files aren't in it.** Seven copies of every screenshot would take too much space. Settings says so.

### Startup and window

- **The system holds the startup setting, not our database.** It can also be changed in Task Manager, and two answers could disagree.
- **Started with the computer, Logbook goes straight to the tray.** If there is no tray, the window opens, or there would be no way to reach it.
- **`Ctrl+K` lists commands and offers a search for anything else.** It doesn't open on top of another panel.
- **If a page fails to draw, a message with a Reload button shows.** Otherwise one bug leaves an empty window.

### Release

- **The license names "Logbook contributors".** It can be changed to a person's name before publishing.
- **A version tag makes a draft release.** Someone should try the installers before they are public. They aren't signed.

## History written by the AI

- **The AI that did the work writes the entry.** It knows more than one that reads the commits afterwards, and it costs no extra session.
- **An AI writes a file, never the database.** Reports then also arrive while Logbook is closed. The folder is in the user's home, because Windows gives the Claude app a private copy of what it writes to AppData.
- **The reminder comes only when files changed since the last report, and once per change.** Committing the same files doesn't count as a change.
- **One entry per feature, session and day.** Reporting again replaces it, but never the user's note.
- **Commits are matched to a session by time.** If two sessions were open, the one that ended first gets it. The Git page shows all of them.
- **Old sessions are found by the files they changed.** Many people start Claude Code in a parent folder, so its own folder doesn't say which project it was.
- **Only requests, file names and the title are copied from a session.** The files can be hundreds of megabytes, and the answers are still there when they are needed for a summary.
- **Summaries of old sessions are a button.** Reading a session is local, but a summary sends it to an AI.
- **A feature is as its last report says.** The user can overrule it, because only they can say that something works.
- **An AI can add a repo, but only after asking.** A no is remembered in `declined.json`, so nobody asks twice. The request waits as a file, like a report, and reports about the repo are accepted right away.
- **The past is filled in by an agent, not by Logbook.** It takes judgment and can take long, so the user should see it and be able to stop it. Logbook writes the chats to files, because a link or command line can't hold them, and says which day and session each one is.
- **Logbook finds the folders, and the agent decides what is a project.** The folders come from the files that were edited in old sessions. Which ones belong together, and what they are called, takes judgment, and the user confirms the list.
- **Signing in to Claude Code happens in its own terminal window.** It can ask for a code there. Logbook only opens `claude auth login` and asks `claude auth status` until it is done, so it never sees the account. It starts when the user presses the button, because a sign-in page that opens by itself looks like an attack.
- **A report about an earlier day gets its time from that day's chat or commits.** It then joins the right card, and doesn't look like the place where the user left off.
- **AIs run their own copy of the program.** Otherwise an open session would block updating Logbook on Windows.

## The Git page

- **It starts with what could be lost.** Work without an online copy is the one thing here that can't be fixed later.
- **The user's agent commits and pushes, not Logbook.** "Logbook never changes a repo" stays true, and a commit made by a button would have a bad message and could hold a password.
- **It doesn't fetch.** That would need the user's sign-in, and it changes the repo.
- **The state is read when the page is open and never stored.** It takes a moment at most, and a stored one would be wrong as soon as a file is saved.
- **Addresses are rebuilt from host and path.** The address of a remote can hold a password or a token.

## GitHub sign-in

- **It uses GitHub's device flow.** It needs no server and no secret, which an app on the user's computer couldn't keep.
- **The key GitHub gives is used once and not kept.** Logbook only needs the name and emails, and what isn't stored can't leak.
- **It doesn't replace the sign-in of git or `gh`.** Logbook never pushes. It only tells the agent which account to expect.
- **The account isn't part of `Settings`.** The window saves all of those at once, and could bring an old account back.

## The look

- **[design.md](design.md) is the rule for every screen.** Later screens have to fit it.
- **The first page is one project, not a dashboard.** People open Logbook to see where they were, and one next step answers that better than figures. The streak and the heatmap are on the Week page.
- **The next step comes from the latest report that has one,** unless a later report about the same feature says otherwise. Done hides it and shows the one before. A new note brings it back.
- **A chat that only fills in the history is not work.** It reads every project, so it would make all of them look used today.
- **The window can be 420px wide,** because it often stands next to Claude. It is the same app with the same pages.
- **The fonts are in the app.** Loading them from a font service would go online at every start. Their licenses are in `public/licenses`, so a build carries them too.
- **Dark is designed first, light is its own set of colors.** Turning dark colors around gives poor contrast.
- **Dropdowns stay real `select` elements, styled with `appearance: base-select`.** The keyboard and screen readers keep working. A system without it shows its own dropdown.
- **The title bar takes the page's color, and stays the system's own.** Snapping and the window buttons keep working. It needs Windows 11; `match_title_bar` in `window.rs` repeats two colors of `tokens.css`, so change them together.
- **Dates have their own calendar,** because the built-in one can't be styled.
- **Each icon is imported from its own file.** Importing the whole package makes the first load in development about a second slower.
- **Base styles are in a CSS layer.** A screen can then always override them, whatever order the files load in.

## Plans

- **A plan item and a feature in the history are the same thing if they have the same name.** So everything that was built is in the plan from the start, and reports need no new tool or id.
- **An AI picks the tag, but the user has the last word.** It comes with the report and only fills an empty tag. Once you chose a tag, or "No tag", no report changes it.
- **The stage is worked out, not stored again with each report.** The latest of two things counts: the stage the user chose, or the last report. "Works" means done, "not tested" means to test, and the others mean doing. Moving something from To test to Done also says in the history that it works.
- **What was worked on keeps its name and can't be deleted from the plan.** The history is where that happens.
- **An idea from the inbox leaves its item there,** linked to the idea, so a screenshot stays with it and no text gets lost.
- **Dragging uses pointer events.** The window takes over the system's drag and drop, for files.
