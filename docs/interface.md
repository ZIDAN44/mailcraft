# How the interface looks

The rules every pane, form and dialog follows, so MailCraft reads as one app. They come from
Windows' own design (Fluent 2), with Apple's and GNOME's guidelines where those differ, and from
an audit of every screen in 0.43 that found each of these decided many times over, differently.
The values live in `crates/ui-egui/src/look/sizes.rs`; the helpers named here are in
`look/widgets.rs`, `look/widgets/` and `dialogs/frame.rs`. Where a test guards a rule, it's named.

## Sizes

- **Type:** four sizes, `sizes::CAPTION` 12, `BODY` 14, `SUBTITLE` 20, `TITLE` 28. Semibold, never
  Bold, for what stands out. No size written as a number
  (`sizes::tests::text_sizes_come_from_the_ramp`); something that isn't text (an emoji, a spacer)
  is a named constant that says why.
- **Controls:** a dialog's buttons, text boxes and drop-downs are `CONTROL_H` 32 tall, the panes'
  and menus' `PANE_CONTROL_H` 26. A dialog's button is at least `BUTTON_MIN_W` 80 wide. A text box's
  words sit in its middle, top to bottom.
- **Corners:** `CONTROL_RADIUS` 4 on controls, rows and fills; `SURFACE_RADIUS` 8 on dialogs, menus,
  cards and boxes; circles for avatars; pills keep round ends.
- **Spacing,** on a 4-point grid: `GAP_S` 8 between a label and its field, `GAP_M` 16 between
  fields, `GAP_L` 24 between groups and as a dialog's margin.
- **Dialog widths:** `DIALOG_S` 360 (a question, one field), `DIALOG_M` 440 (a form), `DIALOG_L` 560
  (a list, an editor); something to read is at most `VIEWER_MAX` 720.
- **Lines:** one line between panes, none round a list or the ribbon's panel beside it; a scroll
  bar at rest is quiet (`theme::tests::a_scroll_bar_at_rest_is_quiet`).
- **Scrolling** stops at the first and last line, never stretching past them (on a Mac it stayed
  stretched while the pointer rested, #150, #338); solid bars come from
  `theme::solid_scroll_bars`, which keeps that (egui's own solid style stretches again).

## Colour

- The app colour (the accent) is for the one main button of a surface, the selection, the unread
  dot and links (`ui.link`, which the theme draws in it). Icons are in the text's colour, dim at
  rest.
- A colour that comes from elsewhere (a calendar's, as its server gives it) is drawn through
  `theme::standing_out`, which keeps 3:1 against the pane in either theme, and what's drawn on it
  takes `theme::ink_on` (`theme::tests::a_servers_calendar_colour_stands_out_in_both_themes`).
- A destructive button (delete for good, empty, remove, replace) is red, `ButtonKind::Danger`.
- A message's own colours in the dark theme: a pale box is a dark shade of its hue, a light grey one
  a little lighter than the pane, a white one the pane's colour; a strong colour (a brand's band, a
  button) stays. Its text always reads on what it's on
  (`theme::tests::a_messages_text_reads_in_every_box`).
- A disabled button looks unavailable (the chrome colour with a border), never like a dark one,
  and what blocks it is said under the field that does.

## Buttons and commands

- Three kinds, plus red: the accent button (one per surface: Send, Save, Connect), tool buttons
  (flat, a fill under the pointer) in toolbars, the ribbon and the reading pane, and outline
  buttons for a dialog's others.
- A dialog's buttons go through `button_row`, in the system's order: on Windows the main button
  first and **Cancel** last; on a Mac and Linux **Cancel** first. Enter presses the main button
  unless it's destructive; Esc is Cancel. A form's buttons at the row's other end
  (`button_row_from`: Print, Delete) go on a line of their own over the others when both ends
  don't fit side by side; they're never drawn over each other.
- Buttons say what they do ("Use this address", "Not now", "Delete folder"), never OK, Yes or No.
- A command is on a surface once: the calendar's views over the calendar, New on the ribbon,
  Reply in the reading pane, the list's filters over the list.
- Toolbars are one row: what doesn't fit goes into ⋯ (`fitted_toolbar`), labels drop before
  buttons do. A button with a menu has a drawn arrow (`menu_tool_button`); a split button's arrow
  is against it (`split_arrow`). An icon alone has a tooltip.
- A module's Home tab is the user's own: **Customize toolbar** (a right-click on the ribbon, or
  File › Options) adds, takes off and orders its buttons. What it can have is that module's list
  in `engine/src/toolbar.rs`; a new Home button goes there and is drawn by its id
  (`ribbon/toolbar.rs`).
- **The Mac's menu bar** has the application menu, File and Edit, in the window's language
  (`i18n::app_menu_word`); File's Close (⌘W) closes the window in front, and Edit's items are
  MailCraft's own, given to the window as their keys.

## Dialogs and forms

- Through `dialogs/frame.rs`: a 20-point Semibold title, the body scrolling while the buttons stay
  in sight, never taller than the window. A form isn't closed by a click beside it.
- An item opened (an event, a task, a contact, a person's card) is a window of its own, as a
  message is (`Dialog::window_kind`, `app/windows/items.rs`): moved and sized as the user likes,
  the next of its kind where the last was, its form filling it (`dialogs::form_width`), its title
  the item's name and what it is. Its form is held apart from the main window's dialog
  (`UiState::item`), so the main window stays at work beside it; one item is open at a time.
  Inside a page (the browser) it's a dialog.
- What isn't the user's to change is shown as words, never as fields: in a meeting someone else
  organised, its title, time, repeat and place are read, and its form offers only the guest's own
  (their answer, reminder, Show as, Private, categories, notes), which is all Save sends
  (`EventForm::is_guest`, `save_params`).
- What's mostly read opens to read: a meeting someone else organised opens to its essentials
  (title, when, the user's answer, place, notes), its guests in a column at the side (under the
  details below `SIDE_BY_SIDE`, at the left from right to left), the notes and the guests each
  scrolling on their own under what stays; a one-line toolbar with Edit first, then what's needed
  less (`fitted_toolbar`, ⋯ for the rest), Close alone at the foot; Edit or a double-click on
  the details opens the form (`pim_dialogs/reading.rs`). What's the user's alone
  there (Show as, the reminder, Private, their answer) changes at once, as a setting does.
  The user's own meeting and what can't be changed open so too; an appointment without guests
  opens to its form, which shows it all.
- A form's choices that aren't what it's about (an event's Show as, reminder, Private) are on a
  toolbar over it, saved with it, not rows of fields, with Delete and Print where the view it
  opens to has them: the foot is Cancel and Save alone; a toolbar button showing its choice is named
  by what it's the choice of ("Reminder: 15 minutes"). A span of time is one line: the date, both
  times and All day, the end's day joining them only when it's another.
- A field's label is over it (`label_over`), never only a placeholder; fields fill the width they
  have, short ones (a port, a year) are as wide as what they hold. An error goes under its field
  (`field_error`), as a sentence that says what to do.
- A one-line text box is a `widgets::line_edit`, its words in its middle
  (`form_fields::tests::one_line_boxes_are_made_here`); a multi-line one keeps them at its top.
- A text box is named for a screen reader, by its label (`labelled_by`) or a name of its own; a
  placeholder isn't a name (`access::every_text_box_says_what_it_is_for`). Its right-click menu
  is Cut, Copy, Paste and Select all (`keys::text_box_menu`), run as their keys; one with a fuller
  menu of its own (the message's text) says so with `keys::own_menu`.
- Menus and drop-down lists are opened through `crate::menus` (`drop_down`, `right_click`,
  `submenu`, a list's `show_choices`), which start their items from the side the text starts on;
  egui's own calls leave them at the left in Arabic and Hebrew (`menus::tests::every_menu_is_mirrored`).
- A right-click menu may start with a row of icons for what's done most with it (`menus::icon_row`,
  a message's: Reply, Reply all, Forward, Archive, Delete), each named on hover and to a screen
  reader; what's in the row isn't in the list again under it.
- What a right-click menu is for stays lit while the menu is open (`menus::lit`): the pointer is
  over the menu by then.
- Up and Down in the message list stop on messages and on collapsed headings; on a heading no
  message is selected, so nothing acts on one out of sight. Left and Right collapse and expand,
  the other way round from right to left.
- A checkbox whose words may wrap uses `checkbox_wrapped`: the box beside the first line. A
  password has an eye to show it (`password_field`); a date has its month to pick from
  (`date_field`).
- **Ask or undo:** what can be undone happens at once, with Undo in the notice
  (`said_with_undo`). Only what can't be undone asks first, in a red button that isn't the default.
- Nothing found or nothing yet is said plainly, with what to do about it ("No rules yet" and New
  rule), never a blank. What couldn't be read is said too, by name, with what to do: "Nothing here"
  alone says there's nothing (`dialogs/person.rs::not_read`).

## Words

- **Sentence case:** a label's first word alone has a capital ("Save as", "Current mailbox").
  Names keep theirs: products, the special folders (Deleted Items, Junk Email), and features
  (Quick Steps, Search Folders, Scheduling Assistant)
  (`i18n::tests::labels_are_in_sentence_case`).
- No full stop after a label, a button or a one-line description; a description is one line.
- Every string goes through `tl!`/`tf!` and is in every catalog. Names MailCraft gives things are
  shown translated: built-in categories (`i18n::category`), a calendar called "Calendar"
  (`i18n::calendar`), numbers as the language writes them (`i18n::number`).
- **Dates** in the window are written as the message list writes them: `dates::day_short` for a
  day and `dates::when_text` for a moment ("Sat Nov 28 03:41" this year, the whole date otherwise,
  in the order the Dates option says). `dates::full_time` is for text that leaves the window (a
  reply's Sent line, certificates, the CLI).

## Icons

- Drawn in code in `look/icons.rs` on a 16-unit grid, MailCraft's own.
- One glyph, one meaning: a new meaning gets a new glyph, never one that already stands for
  something else (`look::icons::tests::a_glyph_stands_for_one_thing`).

## Panes and lists

- A list row has two text sizes (body and caption). Unread is a dot at its start, 8 points across
  in the app colour, in the middle of its first line, and its sender and subject in Semibold,
  nothing more (#413). A mark that is a shape is seen at a glance where the eye starts each row,
  and without its colour (colour blindness, a desktop's high contrast) or in a font whose
  Semibold is near its Regular. A bar at a row's start is the selection's (the folder pane's),
  never another state's.
- A table's header (People's List view, the single-line message list) names its columns in
  Semibold caption, dim; the column it's sorted by says which way with ↑ or ↓. A click on a name
  sorts by it, again the other way; a right-click chooses the columns. Where columns are resized
  (the message list's), the border between two names is dragged to widen one and double-clicked
  to put it back; what's left goes to the column holding the most text (the subject), which
  gives way first when the list narrows. Where columns are moved (the message list's), a name is
  dragged to its new place, a line showing where it goes, and its right-click menu moves it a
  place left or right; the menu lists the columns in the order they stand. A column of
  checkboxes, where there's one, shows the selection (a row's ticks its message in or out, as
  Ctrl+click; the header's selects all, half-ticked while some are), and a new column a user
  didn't ask for stays hidden until chosen, so no one's list changes unasked.
- A row's time is at the end of its second line, the subject's, after its markers, pointed at or
  not: nothing in a row moves under the pointer. Its buttons then are a pane's controls (26), on
  its first line at the end, where its tags give way; in the single-line list, on its one line.
- A long list of names folds to a line: as many as fit and "+N more", which unfolds it, and
  "Show fewer" at its end, which folds it again (a conversation, a message's To and Cc, a
  recipient box). A group of rows folds by an arrow at its heading's start, kept from one start
  to the next where the user would miss it (the folder pane's, Calendar's groups).
- Side panes are 12 points in from the window's edge.
- In Arabic and Hebrew the window reads from the right: what starts a row at the left starts it
  at the right (`bidi::Mirror`, `bidi::row_from_start`), joined buttons and the calendar's days
  run leftward, a dialog's title and rows start at its right and its buttons are at its left
  (`button_row` mirrors the system's order), a form's labels are at its right and their values
  after them (`widgets::Grid`: egui's own grid runs from the left whatever the language), a text
  box's words start at its right (`widgets::line_edit`, `text_area`), and an arrow back or
  forward points the other way (`icons::paint` turns Back, Reply and Forward; Previous and Next
  take `bidi::earlier` and `bidi::later`).
- Settings apply at once, with no Save. One kind of control per kind of choice: a switch (saying
  On or Off) for on and off, segments for two to four choices, a drop-down for more. Options is in
  parts in the File rail, with Find a setting over them.
- There's no status bar. Work in the background is the **Activity** button's, at the top bar's end
  while there's something: a ring round it for how far it all has come, a dot when something needs
  you, and a panel listing each piece, how far it has come, what can be done about it, and what
  MailCraft said lately (`app/chrome/activity.rs`). Work shows where it is too: a ring beside an
  account updating, a bar under a data file being imported. What needs you now is a bar over the
  panes with the button that helps, until it's dealt with or put away. A long job's progress is
  never a notice every few seconds: the panel says it. Work going on by itself shows only once it
  has lasted (`activity::SHOW_AFTER`), on the button, in the panel and beside an account alike
  (`activity::Held`); once shown it stays a moment after it's done, and what comes and goes
  fades: nothing blinks. Send / Receive's own progress window goes the same way, a moment after
  all is done well (not while the pointer is over it, nor when something failed); Esc puts it
  away, and a click outside it once nothing is under way.
- What a list holds is said under its name, quietly ("1,234 items · 12 unread", or "3 selected"
  while several are; after the name in the single-line list), and a folder's on hover in the
  folder pane (`list/counts.rs`): what the status bar's counts were for. The folder pane's own
  number stays the unread count.

## Checking a change

Every view, dialog and typical message is compared with what was saved from the last change
(`crates/ui-egui/src/tests/snapshots.rs`, which says how to save them again).

A change to the interface is looked at in the real app, light and dark, and in German (the longest
labels), as well as tested: `crates/ui-egui/src/tests.rs` draws every pane and dialog headless, and
the tests read what's drawn (`drawn_text`) and what a screen reader is told. A build with the
`screens` feature opens any dialog by number, filled in, for screenshots of every one
(`screens::tests::every_dialog_is_on_the_list` keeps a new dialog from being left out).
