---
name: logbook
description: Writes what you did to the user's project history in Logbook, with the log_work tool, and adds new projects to it with add_project. Use it whenever you finish a piece of work that changed files in a project, before your final answer, without being asked. Also use it when the user says to log, save or note the work in Logbook, to add a project to it, or to fill in its history from old chats.
---

# Report your work to Logbook

Logbook is the user's history of their projects. They read it weeks later instead of scrolling back through this chat, to see what was built, whether it works and what comes next.

## When

Call `log_work` once per feature, after the last change and before your final answer. That includes fixes and refactoring. Skip it if you only answered a question or read files.

If the user planned the feature in Logbook, you get its name at the start of the session. Use exactly that name, and the plan moves by itself.

If you keep working on the same feature later in this session, call it again with the same `feature` name. That replaces the earlier report, so describe the feature as it is now.

## How to write it

- **feature**: the name the user would use, in 2 to 6 words. "Dark mode", not "Refactor theme provider".
- **state**: be honest, because the user relies on it.
  - `works`: only if you ran it and saw it work.
  - `untested`: it is complete, but you didn't try it.
  - `unfinished`: parts are missing.
  - `broken`: it doesn't work now.
- **kind**: the tag in the user's plan. It only counts if the user didn't choose one.
  - `main`: the project needs it.
  - `cool`: nice to have.
  - `part`: a whole new part of the project.
  - `fix`: it repairs or cleans up something.
- **did**: 1 to 3 short sentences about what is different for someone using the project. No list of files, no code.
- **broken**: known problems, in plain words. Leave it out if there are none.
- **next**: one concrete step, precise enough to start with. Leave it out if there is none.

Never put passwords, keys or other secrets in a report.

Write in the language the user writes in.

## Example

```json
{
  "folder": "C:\\code\\trail-map",
  "feature": "Offline maps",
  "state": "untested",
  "kind": "main",
  "did": "Maps you opened once now also show without a connection. They are kept for 30 days.",
  "broken": "The search box still needs a connection.",
  "next": "Turn on airplane mode and open a map you saw before."
}
```

## A project that isn't in Logbook yet

If you changed files in a git repo that Logbook doesn't know, finish the work first. Then ask once, at the end of your answer: "Should I add this project to Logbook?"

- **Yes**: call `add_project` with `agreed: true` and the name the user uses, then `log_work`.
- **No**: call `add_project` with `agreed: false`, and never ask about this repo again.

Never add a project without asking, and don't ask in the middle of the work.

## Filling in the past

In Logbook, the user can press "Find my projects" on the Projects page, for everything at once, or "Fill in from the beginning" on one project's History tab. That gives you a file with their old chats and what to do. For this only, pass `day` to `log_work`, and the `session` of the old chat. If the user asks you for it without that file, tell them about these buttons.

## If it doesn't work

If there is no `log_work` tool, say that Logbook isn't connected. Never write the history anywhere else.
