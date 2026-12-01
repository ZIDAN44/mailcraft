# Keyboard shortcuts of your own

MailCraft has Outlook's shortcuts. To change them or add your own, put a `keymap.json` file in
the folder with MailCraft's account list and settings: `%APPDATA%\MailCraft` on Windows,
`~/Library/Application Support/MailCraft` on a Mac, `~/.local/share/mailcraft` on Linux, the
folder `--data` or `MAILCRAFT_DATA` names, or a portable copy's `MailCraftData`. MailCraft reads
it as it starts, so restart it after a change. The browser version has no such file.

Each entry names a key, or two keys pressed one after the other, and the command it runs, by the
id `mailcraft-cli commands` lists:

```json
{
  "j": "list.next",
  "k": "list.prev",
  "e": "mail.archive",
  "g i": {"command": "folder.unified", "params": {"role": "inbox"}},
  "g s": {"command": "folder.unified", "params": {"role": "sent"}},
  "Ctrl+Shift+M": "mail.new",
  "Ctrl+R": null
}
```

- **A command:** its id, or `{"command": id, "params": {…}}` with the params it takes (the same
  as `--cmd id=params` gives it).
- **`null`:** the key does nothing, its own command taken away.
- **Two keys:** written with a space between them (`g i`), the second within two seconds of the
  first. A key that begins two keys does nothing alone.
- **Keys:** a letter, a digit or a key's name (`Enter`, `Escape`, `Delete`, `Down`, `PageUp`,
  `F5`, `Plus`…), after `Ctrl`, `Alt` and `Shift` (`Ctrl+Shift+R`). `Cmd` is `Ctrl` too, so
  one file serves a Mac and a PC. Letters are the same in either case; `Shift` is written out.

Every key the file doesn't name keeps MailCraft's shortcut. As MailCraft's own, a single key
without `Ctrl` or `Alt` is typed while a text box has the keyboard, and F6, Ctrl+E and Esc stay
what they are.

MailCraft asks before what it can't undo, so a key never runs those commands: removing an
account, deleting a contact, emptying or deleting a folder, or deleting mail for good (a
`"permanent"` param). A key bound to `mail.delete` asks first in Deleted Items, as the Delete
key does.

A file MailCraft can't read leaves its own shortcuts as they are, and says why. An entry it can't
use (a command id it doesn't have, a key it doesn't know) is left out: MailCraft says which, and
its log says why.
