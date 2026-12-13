# Design: Logbook

The rule for every screen. Change it on purpose.

Logbook answers one question: where was I? It is open all day, often next to Claude, so it is calm. Each screen has one thing to look at, and the rest is quiet.

## Meaning

- The next step is the largest thing in the app. It stands alone, with one filled button.
- A session is a stone, and a day is a stack of them. The icon is the same idea: a cairn, the stones that mark a trail.
- A color belongs to a project, or says how something stands: works, not tested, unfinished, broken, or how far along a plan is. The four tags of a plan have their own colors, which no state uses. Everything else is ink. Never color alone: the word is always there.
- Only the open project shows its color in the stacks.

## Tokens

`src/styles/tokens.css` is the source of truth.

- One surface (`paper`), and `paper-2` for a group that belongs together. Menus and dialogs float on `up`, with the only shadow.
- Fields and buttons are a fill of 8% ink, so they work on every surface. They have no outline.
- Font: Schibsted Grotesk, 15px. Atkinson Hyperlegible Mono is for code, paths and commit numbers only.
- Corners: 8px for a chip, 11px for a control, 12px for a row, 16px for a group, 20px for a dialog.

## Layout

- Wide: pages on the left, nothing else. The projects are on the Projects page.
- Under 820px the sidebar gives way to a bar with the title, search and a menu, and the first page lists the other projects below the stacks. Every page works down to 420px.
- A list that opens something has no lines between its rows. Pointing at a row fills it.
- Something that is opened to read and edit, like an idea, comes in from the right, and the list stays in sight.
- Each page gets the layout its task needs. No grids of equal cards.

## Controls

- Primary: filled with ink, at most one on a page. Others have a light fill, and the least important ones are only text.
- Text that can be edited in place shows its field when you point at it.
- Dropdowns, dates and checkboxes have the app's own look: `select` is styled in `base.css`, dates use `DateField`.
- Icons are Phosphor, regular weight, 16px to 19px.

## Words

- A hint or label of one sentence has no full stop. Several sentences keep theirs, and so do errors.

## Motion

- Things travel, they don't appear. The marker moves to the open page or tab, and in a narrow window the name moves from its row to the top.
- A screen comes from the side you moved to: tabs from the left or right, pages from above or below. A project's name travels from its row to the title.
- A card you drag leans the way it goes, a slot shows where it lands, and the others make room. It looks the same when a report moves it.
- The stones settle one after another, once, when Logbook opens. A finished step leaves upwards and the next one follows it.
- Everything else is under 300ms, only moves, fades or scales, and can be interrupted.
- Whatever a hotkey opens is there at once. With reduced motion nothing moves.

## Long text

- A name that has to be cut keeps the whole text in its title attribute. A branch loses its middle, a commit title ends after two lines.
- A date or a number is never cut or wrapped, and has thousands separators.

## Not used

- Cards inside cards, small labels above headings, capitals with wide spacing, middle dots, arrows after links, gradients, and shadows on anything that doesn't float
