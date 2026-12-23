# Terminals

## Window

One bar tops the window: the logo (opens the [home page](servers.md#home-page)),
the tabs, **+** (local terminal), then *Sync* (for a tab with several panes),
search, snippets, tunnels, [files](tools.md#files) and the Kerberos ticket.

- The ticket shows its remaining time: orange in its last hour, red once ended.
- Pointing at a button shows its name and shortcut.
- When tabs do not all fit, a button lists the others and counts them. A tab not
  shown gets its cross when pointed at.
- Workspaces and quick connection are in the menus, the palette and their
  shortcuts.
- On macOS the bar replaces the title bar: drag a free part to move, double click
  as on a title bar.
- On Linux there is no menu bar: the button at the start of the bar opens the same
  menus.
- Where the desktop draws no title bar (GNOME under Wayland), the bar carries the
  window buttons, moves the window when dragged, maximizes on double click, shows
  the desktop menu on right click, and resizes by its sides and corners.

Icons come from [Lucide](https://lucide.dev); their licence is in
`crates/sgkterm-app/assets/icons`, which also names those drawn for this project.

## Tabs and panes

A tab holds up to 16 terminals.

| To | Use |
|---|---|
| Divide side by side / top and bottom | ⌘D / ⇧⌘D (Ctrl+Shift+D / Ctrl+Shift+E) |
| Go to the next pane | ⌃⌘ and arrows (Ctrl+Shift+arrows) |
| Close the pane / the tab | ⌘W / ⇧⌘W (Ctrl+Shift+W / Ctrl+Shift+Alt+W) |
| Move the pane to a new tab | ⌥⌘T (Ctrl+Shift+Alt+D) |

**New pane.** It connects nothing yet. It offers the same server (Return), a local
terminal, a search (*Find a server…*), a quick connection, or the panes of another tab.
The search opens the command palette over the pane: a server found there opens in
the pane, and Escape brings the choice back. Escape closes the pane, unless nothing
else is left. While it has the keyboard, a server chosen anywhere goes into it. *Open beside* puts a server next to the focused pane.

**Sizes.**

- A pane is never smaller than 20 columns by 5 rows.
- Drag the lines between panes with the mouse.
- While panes share the tab equally, adding or closing one keeps it so. Sizes set
  by dragging stay until *Even out the panes*.
- A terminal takes its new size once it stops changing, never under 20 columns:
  what a narrower window cannot show is hidden. The cursor line is cut at the edge
  rather than rewrapped, as the shell writes it again.

The right click, the *Pane* and *Tools* menus and the buttons of the bar give the
same actions without a shortcut; *Even out the panes* is also in the palette.

**Closing.** A session that ends normally closes its pane. Closing a tab that
still runs several sessions asks first. Moving a pane to a new tab keeps its
session and stops synchronized input.

**Tabs.** A tab follows the pointer when dragged: along the bar it changes place;
dropped on the side of a pane, its sessions move there; on an empty pane, they take
its place. A tab with several panes is named after them, such as `web1 ×2, db`.
Its right click opens, divides, synchronizes, saves as workspace and closes.

A server can open nothing of its own in a session: every channel it asks for
(display, connection to this computer) is refused, and so is the agent unless the
session [lends it](connecting.md#agent-forwarding).

## Synchronized input

⇧⌘I (Ctrl+Shift+I), or *Sync*, repeats what you type or paste in a participating
pane to every participating pane of the tab.

> **Passwords are repeated too**: SGKterm cannot tell what a program asks.

- Off by default, never saved. It stops when another tab is shown or the computer
  sleeps.
- A banner stays in sight and each pane says whether it takes part. ⌥⌘I
  (Ctrl+Shift+Alt+I), or right click, removes or adds the focused pane.
- The mouse, the wheel and answers to SGKterm's own questions are never repeated.
- A pane that asks something, has not reached its shell or whose session ended
  leaves, and does not come back by itself. A new pane does not join.
- A **sensitive** server takes part only once ticked in a question, each time. A
  server reached from the shell of a pane, or typed as an address the inventory
  does not know, is not recognised as sensitive.
- A paste with a line break, even a final one, is confirmed.

## Workspaces

⇧⌘O (Ctrl+Shift+Alt+O). *Save this tab* keeps its panes and where each came from,
under a name; *Open* reopens them in a new tab. A server of the inventory is
followed when renamed or moved; one that is gone gets a pane saying so. Nothing
else is kept: no secret, no history, no synchronized input.

## Command palette

⌘K (Ctrl+Shift+P), the *View* menu or the magnifying glass. One search over
commands, folders, tags, servers, workspaces, snippets, tunnels and themes.

- Every word must be found in a line: name, description, server address, folder
  and tags, snippet tags, or kind of line. Snippet text is not searched. Closest
  names come first.
- Return or click acts. Escape, the same shortcut or a click outside closes.
- A command runs; a server opens in a new tab or in the focused empty pane; a
  workspace opens its tabs.
- A snippet or tunnel only opens its [panel](tools.md); nothing is sent or
  started. A theme opens the theme list.
- Only commands that apply to the focused terminal are listed.

## Search and links

- ⌘F (Ctrl+Shift+F) searches from the newest line. Return goes up, Shift+Return
  down, Escape closes; the match stays selected. Case counts only if you type an
  upper case letter.
- Holding ⌘ (Ctrl) over an address underlines it and shows where it really leads,
  including links whose text says otherwise (OSC 8).
- Only `http`, `https` and `mailto` addresses open, none with an account before
  the server name. Spaces, controls and non-ASCII characters are percent-encoded,
  so that nothing looks like what it is not.

## Keyboard

SGKterm offers the first level of the
[kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/),
*disambiguate escape codes*. There is no setting: nothing changes until a
program asks, and the usual keys come back when it gives the keyboard back.

While a program asks, `m` being 1, plus 1 for Shift, 2 for Alt and 4 for Ctrl:

| Key | Sent | Usually |
|---|---|---|
| Escape | `CSI 27 u` | `ESC` |
| Enter, Tab, Backspace alone | unchanged | |
| Enter, Tab, Backspace with a modifier | `CSI 13 ; m u`, `CSI 9 ; m u`, `CSI 127 ; m u` | often as without it |
| Ctrl or Alt with a character (Ctrl+C) | `CSI code ; m u` (`CSI 99 ; 5 u`) | a control character, or `ESC` then it |
| Arrows, Home, End | `CSI A`…, even in application cursor mode | `CSI A` or `ESC O A` |
| F1, F2, F4 alone | `CSI P`, `CSI Q`, `CSI S` | `ESC O P`… |
| F3 | `CSI 13 ~`, or `CSI 13 ; m ~` | `ESC O R` |

Text typed without Ctrl or Alt is sent as text. On macOS, Option with a
character still types its symbol, unless the setting makes Option act as Alt.

- **Given back:** by the program itself; when its command ends, with shells that
  signal their commands; on reconnecting; when the terminal is reset.
- **Each screen and each pane has its own state.** A full-screen program does not
  change what the shell has. With synchronized input, each pane receives the keys
  as its own program asked for them.
- **Who can ask:** whatever is written to the terminal, so also a file that
  contains the sequence and is shown. It only changes how your keys are sent.
- **A program that died:** on a server that does not signal its commands, the
  keys stay as it asked, and Ctrl+C no longer interrupts. Type `reset` and press
  Enter.

Limits:

- The other levels (releases and repeats, alternate keys, all keys as escape
  codes, associated text) are neither offered nor announced.
- Keys of the numeric keypad are not told apart from the others.
- With Ctrl and Shift, a key that is not a letter is named by the character it
  types, which depends on the keyboard layout.

## Pasting and the clipboard

- A paste of several lines, in a program that does not ask to be told of pastes,
  is shown and confirmed first.
- When a program writes to the clipboard (OSC 52), its terminal says so until you
  type there.
- Selecting text keeps it for the middle button, which pastes it where you click,
  as in most terminals; on Linux the selection is shared with the other programs
  of the desktop too. Once nothing is selected, it pastes the clipboard if you copied something since, else the last selection, else the clipboard. A program that
  follows the mouse gets the click instead, unless you hold Shift.

## Text fields

Fields behave like those of the system: drag or Shift-click to select, double
click for a word, triple click for all, Option (Ctrl) with arrows or Backspace to
move or erase by word, ⌘Z and ⇧⌘Z to undo and redo, right click for cut, copy,
paste and select all. In a hidden field, text can be selected and replaced, never
copied or cut, and nothing is kept for undo.

## Pictures

Programs using the iTerm2 sequence (`imgcat` and others), whole or in parts,
show PNG, JPEG and GIF pictures. Kitty and Sixel are not read.

`imgcat` is not part of SGKterm: it is a script of
[iTerm2](https://iterm2.com/documentation-images.html), which only iTerm2 adds
to the `PATH` by itself. Copy it where you want to use it, on a server for
example.

## Themes

*View* menu or right click. The highlighted theme shows at once; *Apply* keeps it.

- One theme is used at all times, unless *follow the system appearance* is ticked:
  then you choose one for light and one for dark.
- Three dark and three light themes are shipped, with tested contrast.
- *Import* takes `.itermcolors` files, copied to the `themes` folder; the choice
  is kept in `themes.toml`.
- *Delete* (asked twice) removes the copy of an imported theme.
- Colours are read in the colour space the file names, as iTerm does: a Display P3
  file (what recent iTerm versions write) is brought to sRGB, so that it looks the
  same. The older *Calibrated* space (generic RGB of macOS) is converted too. Colours
  of a file that names no space, or sRGB, are taken as they are.
- *Edit…* changes an imported theme: its name (its file follows) and each colour,
  typed as `#rrggbb`: text, background, cursor, selection and the sixteen colours
  of the palette. It is saved as an sRGB file. On a shipped theme the button reads
  *Customise…*: the shipped theme stays as it is and a new theme is made, proposed as
  *name custom*, under the name you give. Unchanged, the copy looks exactly like the
  original: the bar around the terminals is kept in the file with the colours. A name another theme bears is refused. A sample of a terminal at
  the top shows the colours typed, and each field says what its colour is for. Each
  colour shows in a square beside its field (crossed out if what is typed is none); the
  field that has the keyboard opens a picker under it: a square (saturation and
  brightness), a hue slider, and the colours already in the form to take one for
  another. What you change shows at once behind the form, on the
  terminals and the bars; *Cancel* gives the theme back as it was.
- *Opacity (%)*, from 10 to 100, is set in the same form, after the colours: typed, or
  with a slider that opens under the field (the sample shows stripes through its
  background, as the window will). Under
  100, the background of the terminals lets what is behind the window show
  through (the text, the colours of a program and the bars stay opaque). The home
  page, which is no terminal, stays opaque. The opacity belongs to the theme and is
  kept in its file (`SGKterm Opacity`, ignored by iTerm).
- If the text of an imported theme is hard to read, dialogs and the tab bar keep
  the default colours.

## Shortcuts

*Settings…* → *Keyboard* (also *Shortcuts…* in the *SGKterm* menu or by right click) lists every command. Type to search
by name or by shortcut (Backspace takes a letter back, Escape clears the search).
Return or double click, then the new keys. Delete removes a shortcut; a button
restores the defaults.

- Keys used by another command are taken from it only after confirmation.
- Refused: keys terminal programs need (on macOS a shortcut needs ⌘, Control-Tab
  or a function key; on Linux Super, Control with Shift or Alt, or a function key),
  the tab numbers, and on macOS ⌘ with a digit, ⌘↩, ⌘E, ⌘⌫ and ⌘A.
- Only your changes are written, in `shortcuts.toml`, separately for each system.
- Letters are those printed on your keyboard. Defaults using other signs follow
  the same physical keys on other layouts.

| macOS | Linux | Command |
|---|---|---|
| ⌘T | Ctrl+Shift+T | New tab |
| ⌘N | Ctrl+Shift+N | Quick connection |
| ⌘K | Ctrl+Shift+P | Command palette |
| ⌘W | Ctrl+Shift+W | Close the pane |
| ⇧⌘W | Ctrl+Shift+Alt+W | Close the tab |
| ⌘D | Ctrl+Shift+D | Divide side by side |
| ⇧⌘D | Ctrl+Shift+E | Divide top and bottom |
| ⌥⌘T | Ctrl+Shift+Alt+D | Move the pane to a new tab |
| ⌃⌘ and arrows | Ctrl+Shift+arrows | Next pane that way |
| ⇧⌘I | Ctrl+Shift+I | Synchronized input |
| ⌥⌘I | Ctrl+Shift+Alt+I | Leave the pane out of it, or take it back |
| ⇧⌘O | Ctrl+Shift+Alt+O | Workspaces |
| ⇧⌘S | Ctrl+Shift+S | Snippets |
| ⇧⌘T | Ctrl+Shift+Alt+T | Tunnels |
| ⌘O | Ctrl+Shift+O | Home page and inventory |
| ⇧⌘K | Ctrl+Shift+K | Kerberos ticket |
| ⌥⌘→ or ⌃Tab | Ctrl+PageDown or Ctrl+Tab | Next tab |
| ⌥⌘← or ⌃⇧Tab | Ctrl+PageUp or Ctrl+Shift+Tab | Previous tab |
| ⌘1 to ⌘9 | Super+1 to 9 | Tab of that rank, 9 being the last; the digit keys also without Shift |
| ⌘, | Ctrl+Alt+, | Settings |
| ⌥⌘, | Ctrl+Shift+Alt+K | Shortcuts |
| ⌘C, ⌘V | Ctrl+Shift+C, Ctrl+Shift+V | Copy, paste |
| ⌘X | Ctrl+Shift+X | Cut, in the text of a snippet |
| ⌘F | Ctrl+Shift+F | Search the terminal and its history |
| ⌘G, ⇧⌘G | Ctrl+Shift+G, Ctrl+Alt+G | Next occurrence above, below |
| ⌘-click | Ctrl-click | Open the link |

A right click in a terminal offers most commands. When a program uses the mouse,
hold Shift to get the menu or to select. Leaving a shell closes its pane, and the
tab with the last one.

## Font

*View* → *Fonts…* (also *Settings…* → *Appearance*) lists the fonts of the computer whose letters
all have the same width (a terminal needs it), JetBrains Mono NL, the usual one,
first. Six more are shipped with the application (Source Code Pro, IBM Plex Mono, Hack,
Roboto Mono, Inconsolata and Fira Mono), whose licences are in its *Licences*. Some
have no italic of their own. The box *Show all fonts* adds the fonts whose letters
differ in width, tagged as such: a terminal shows them badly (its columns and cursor
are misplaced), so they are only listed on request. Each is shown in its own letters on a line of text that tells easily
mistaken characters apart, and the highlighted one shows at once in the terminals
behind. Type in the search field to narrow the list; ↑ and ↓ move, Return applies, Esc
leaves the font as it was. The choice is written at once as `font` in `settings.toml`
and applies at once, as a theme does. If the font is no longer installed, the shipped one is used.
