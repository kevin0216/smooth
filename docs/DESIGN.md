# How Smooth works

This is the map: what the parts are, which rules hold them together, and the reasons that cannot be read from the code.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written so that the program may die on the next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There are no frames, no polling for things that can
   announce themselves, and what must be polled (processor load, for example) is polled only while it is on screen.
3. **What moves is moved by the compositor.** The program says where things should end up; Windows' own compositor gets them
   there, on its own thread and at the refresh rate of each screen. A busy program does not make a movement stutter.
4. **What can be decided without Windows is decided in `core`** and has tests.
5. **No guest code in other programs.** No injection, no hooks inside other processes, no changed system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, input methods, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows covering all of it:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.

One pair per screen, however many islands there are, is what makes a pill able to grow into a panel without any window being
resized. With *Floating panels* enabled, the same pair draws the panel separately and leaves the islands in place.
Neither window ever takes part in Alt+Tab, Win+Tab or “show desktop”.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`). Nothing we paint can be above
them, so the cards of Alt+Tab go to the window manager as a whole (`compose/deck.rs`): picture, number, button, names, and the frame
around the chosen one.

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

Three backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass) and *solid* (also used when Windows is told to show no transparency).

The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`).

## Movement

`motion` describes springs by angular frequency and damping, and keeps an exact model of each one that runs. When a movement is
interrupted, the model supplies the position and the velocity at that moment and the next spring starts from there. This avoids asking
the compositor, whose answer would be a frame old.

It is also why every spring is told where it begins (`compose/pose.rs`, the only place that makes them). The compositor would find out by itself,
but only at the moment the spring is to run. If what it moves is gone by then, the window manager crashes and takes the whole screen along. All it
takes is a panel that is closed within the frame in which it has opened. So a `Pose` keeps the models for the place, the size and the angle of
a visual. Curves, such as a fade or the hop of an icon, may look for their beginning themselves.

Measured, because the documentation says otherwise: what the Windows spring animation calls `Period` is `1/ω`, not the time of one
oscillation.

Four things move on layers of their own, so that they never have to know about each other:

- An island sits in a *carrier* (`compose/play.rs`) that takes it over the edge of the screen and back. All islands set out from the pointer: the delay grows
  with the distance to it, and what is close starts smaller and is damped less, so it swings further. That is why the bar looks fullest where the
  pointer is. A carrier that is called back halfway turns around where it is.
- An app icon is two visuals. The outer one glides along the bar and grows under the pointer, by an expression; the inner one is squashed by a click,
  hops, and dips when a window goes into it. The list of windows tells of that, whoever has minimised it. A click that does so has its dip at once,
  and notes it in the list, so that there is no second one.
- The highlight of a button is squeezed, and a round light clipped to the button spreads from the click. It is thrown away afterwards.
- A QR code is painted once, as it is in the end. On top of it is a cover with the colours from before, which goes away dot by dot (`play::dissolve`).
  How opaque a pixel of the cover is says when that is its turn, and the compositor lowers a single number for all of them.

A page can become higher or lower while it is open. If its view has a fold (`Out::fold`), what is above it keeps to the upper edge of the glass and
what is below it to the lower one. The part between them shrinks into the room that is left, or grows with it. All of that follows the height of the
glass by expressions, so it is never ahead or behind, and can turn around halfway.

To put a moving value somewhere *at once*, start an animation of a millisecond (`glass::put`). Stopping the old one and setting the value looks right
and is wrong now and then: the compositor skips a value it believes to be there already, and does not know where an animation has left it.
For the same reason a spring from a value to the same value is not started at all.

The cards of Alt+Tab are in a tree of their own, which knows no springs and nothing of the glass below, here the pill on its way to the
panel and back. So the tree is cut to the edges and corners of the glass, and those get the movement of its five numbers (`glass::Way`) as
curves in pieces of 16 ms, calculated from the models of the springs. Cards that are ahead of glass that grows stick out of it, and so do
those that are behind glass that shrinks. So on glass that shrinks they are handed over at once. On glass that grows they come last, right
before the loop waits and after the glass, which the compositor sends as soon as the thread looks for messages. Even in the same frame the
cards set out earlier, so they wait for 12 ms.

If Windows is set to show no animations, values jump and only short fades remain.

## Painting

A view is a function `fn(&mut Ui)`. It draws itself and, in the same pass, records what it is made of: clickable spots with their action and
accessible name, and things that must move (progress, wave, caret, running text, a code). The record is then used for hit
testing, keyboard focus, hover frames and screen readers. There is no tree of widgets that could disagree with the picture.

Everything that changes has a topic (a bit). A message sets bits, and a surface repaints if it cares about one of them. Long lists are
painted in strips, only near what is visible.

Direct2D draws into composition surfaces. The device is WARP, Windows' software rasteriser: the pictures are small and
rarely change, and on the computer this was written on the driver of a hardware device alone took the program from 31 to 110 MB. The blur, the springs and the blending are done by
the compositor on the graphics card either way. The device can be lost at any time, so everything on it can be rebuilt.

Painting can also fail. Then the rest is painted all the same, and what is missing gets a new page a moment later, then with more and more time in
between. Every fifth attempt makes everything anew, down to the connection to the window manager. The same happens when that one has started
again (`WM_DWMCOMPOSITIONCHANGED`), as it knows nothing of what was there. If it is not ready yet, it is asked again every two seconds. Whatever is
dropped takes itself out of the picture, so nothing stays on the screen when something goes wrong halfway.

What nobody can see is not painted: while the screens are off or locked, or the bar is away. A screen only notes the topics (`Overlay::missed`) and
makes up for them later. With the screens off, only the clock is painted once a minute, which brings everything else along. Windows may be wrong
about that, so whoever presses a key or a button counts as somebody who sees. And whoever wants to know where something is on a bar that is away has
to bring it up to date first (`catch_up`).

Icons are taken straight from the files they are in. The usual way, `IShellItemImageFactory`, leaves every icon it has touched in a list of the shell's, at
256×256 and for as long as the process lives, which made 48 MB for some 230 apps.
A program with no icon in its file is asked for the one its window shows.

Icons come in one by one, dozens of them when Start opens, so they are painted together, every 60 ms at most. The first page of Start is
prepared five seconds after the list of apps has come (`views::start::ahead`), with the icons, the recent files and the programs that search knows.
Pictures of files on other computers have a thread to themselves, because one that is switched off lets everybody wait. For the same reason, a recent
file on a drive of the network is listed without a look whether it is still there.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

A window procedure only writes down what happened. Nothing re-enters the program halfway through a change, which is what makes one
mutable `App` possible without locks.

Four things learned the hard way:

- wait in `GetMessageW` with a timer, not in `MsgWaitForMultipleObjects`: the compositor sends out changes from inside `GetMessageW`;
- `GetMessageW` handles *sent* messages without returning, so an event written down there is followed by a posted one;
- the dispatcher queue controller must live as long as its thread;
- do not touch the compositor in a tick that changes nothing, because every touch makes it draw a frame.

Slow work (files, network, icons, sound, media) lives on other threads and answers with messages. Some of that is easy to overlook:

- The files of the shell are written by the thread `disk`, in order. The interface hands over the text and goes on. Only when it ends does it wait
  for them, two seconds at most. If something goes wrong with one of them, the others are written all the same (`util::worker`).
- The clipboard belongs to whoever has opened it, and what is on it may come from a program that takes its time. So all of it happens on the
  thread `clipboard` (`jobs::Board`). The interface waits a quarter of a second for text, and lets others talk to its windows meanwhile (`util::wait`).
  Pictures are converted before it is opened, or after it has been closed.
- A service of Windows that hangs never answers. `util::answer` gives up after 15 seconds, so that the thread that has asked can go on.

Windows tells every window about new settings, screens and devices, and a new taskbar as well. Only one of ours listens (`util::HOST`), or everything
would be done several times over.

## Keys

The low-level keyboard hook has a thread to itself and only runs a small state machine (`platform/keys.rs`, tested key by key). If the hook did
not return within the time Windows allows, it would be removed without notice, so nothing else may happen there. The machine also compares
its idea of the held keys with the real one, since key releases disappear behind the lock screen and administrator prompts. And a release always
goes where its press went: if Windows saw Ctrl go down and not come up, it would stay down for every program.

Windows opens its own Start when Win is released and no other key came in between, so a key without a meaning is slipped in. While some games
run, even minimised, Windows takes no keys from other programs. That is tried out at every press of Win. If it fails, Windows never hears
that Win is down, and what it would have done with Win+E and the like is done by the shell (`Key::Native`). What would only show up on the bar, such as
the volume, stays with Windows in a game, where there is no bar.

If the interface stands still, nobody would answer the keys. So the hook asks Windows about it (`util::stuck`), and leaves them all to Windows for
as long as that lasts. Keys that are older than five seconds when the interface gets to them are forgotten.

Not everything that changes the volume is a key. A gesture on the touchpad goes straight to Explorer, which shows its bubble. The keys for the
brightness never reach a program either. So the pill speaks instead of that window, which is hidden (`platform/bubble.rs`).

Hiding it is not enough. Explorer has one window for all its bubbles and shows it again at every key. The first time it takes 30 ms to come up, but
from the second one on it is on the screen before anybody hears of it. So it is see-through as well (alpha 0), until Explorer has been done with it
for a while. What it is about can be read the way a screen reader does, from its slider, but only while it is shown. If it is about something else,
such as the camera, it is given back, 10 to 20 ms late. After a crash the watcher of the taskbar gives it back, or the next start.

A window that cannot be read is judged by the time (`core/bubble.rs`): it is about what changes at the moment it appears. One without the other is
somebody else's business, such as a program that sets the volume by itself. Windows tells every new brightness as a power setting. The light sensor
and the charger change it without that window, and the pill says nothing. At the end of the scale a key changes nothing any more. Then only the
message for the key itself can tell (55 for shell windows, not documented, and maybe not sent by every version of Windows).

## Input methods

Windows tells only those programs about a switch that load every input method into themselves, and none about the mode in another program. So
`platform/ime.rs` looks: after a key that may have switched something (`Key::Typing`), when another window comes to the front, and every two seconds
while somebody is at the computer. It asks the window with the keyboard for its language, and the input method of that window for its mode. A window
that does not answer within a tenth of a second has none. With one plain keyboard there is nothing to tell apart, so nothing is asked.

The method and the mode chosen in the panel are meant for the program below. So the panel closes, and the switch waits until that program has had the
keyboard back for a moment. Without the wait, its text field kept the mode of the method before. A click on the sign on the bar takes the keyboard
from nobody, so there the mode changes at once.

Win+Space marks a method in a list, and letting go of Win switches. This list never takes the keyboard, so nothing has to wait, and as long as a
method is marked the hook passes on the arrows and Esc (`Key::Method`). Win can also be let go of where the hook does not see it, such as on the lock
screen. So the list looks whether Win is still down before it closes, and switches by itself if it is not.

Win+S can stand for Win+Space. If our list answers to that, both are the same key to the state machine. If it is switched off, or a program in full
screen covers the bar, Windows gets a Space instead of the S and shows its own list.

`core/ime.rs` knows the signs. The bar is as wide as the widest of them, or everything beside it would move with every switch. Language and mode stand
close together as a pair. A click counts for the nearer sign, and what lights up under the pointer (`Spot::lit`) goes around that one alone.

## The row

All islands are one row, and the apps take what the others leave. When that is too little for them, processor, memory and disk say less: first a ring
and a number, then only the ring with the sign in it (`views/bar.rs`, `Form`). The one furthest from the pill begins, and all of them are
rings before anybody has to go. Which form an island has follows from the width it was given, so the row is the only one to decide.

An island that grows into a panel pushes the others aside. It gives way first (`hold_for`), as long as it covers the place it has come from. Then
the gauges shrink, and only then does the outermost island leave.

## What islands tell

An island can tell something for a few seconds (`State::tell`), such as that the charger is weak or that something was pushed. It grows away from the edge
of the screen, and what it always shows stays where it was, to within a pixel: whoever is about to click the clock still hits it. What is told is content of
its own (`views::key` has its number), so it fades in while the rest is only painted again. When it is over, it fades where it was (`Page::retire`).

Several notices of one island take turns (`core/turns.rs`). Each stays for two and a half seconds at least while others wait, and the last one as long as
a notification does. A newer word about the same thing takes the place of the older one. If nobody can see the island, or if its panel is open, the pill says
it instead. While *Do not disturb* or a focus is on, nobody does.

The bolt that flashes is a shape of the compositor with an animation that repeats (`compose/parts.rs`, `Flash`). The program sleeps meanwhile. Where Windows
shows no animations, the bolt is only yellow.

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.

## The order of names

Windows sorts the names of the apps, because it knows the strokes and the sounds of Chinese characters (`names::arrange`). Every region has its own
order for those, so a choice in the settings is the name of a region: `zh-TW` goes by strokes, `zh-CN` by Pinyin, `zh-TW_pronun` by Zhuyin. It counts
only for names that begin with such a character, and those come last. All others are sorted as in the region of the user.

The headings are those of Windows too (`CharacterGroupings`), for the region of that order. It has a table for Zhuyin as well, but does not hand it
out, so there is one in `platform/names.rs`: each sign with the first character under it. Some orders have Korean names among the Chinese characters;
they are kept apart and have the headings of `ko-KR`. What stands under a heading, folders included, is decided in `core/groups.rs`.

All of this is worked out when the apps, their folders, the order or the region change, and not each time Start opens.

## Search

Everything Smooth knows already is looked through at every key, which takes a few milliseconds (`shell/search.rs`). Files arrive a little later from
the index of Windows; nothing is indexed here.

Only if nothing is called what was typed does `core/search.rs` count what may have gone wrong: letters that are wrong, missing, needless or have changed
places. One error is forgiven from five letters on, and two from eight. In a word of four another letter makes another word, so only two letters
that have changed places are forgiven there. Apps found this way come before the web, and after files that are called so.

The index knows nothing of typing errors, but it knows patterns. So it is asked for all that one error can make of a word, such as `*ch*gelog*`, and
the answers are then judged like any other name. Among so many files there is always one that is similar to a short word, so those come after the web.

Windows shows the names of its own apps in the language of the user, even to a program that speaks English. But the files of the shortcuts are in
English everywhere (`System.AppUserModel.BestShortcut`), and so are the packages of the Store. Some of these have names from long ago, such as
`ZuneMusic` for the Media Player, so there is a short list of them.

What can be started by its name is found as in the Run box: in the folders of `PATH`, and where programs have registered themselves (`App Paths`).
They are read each time Start opens, on another thread, so that no key has to wait for a disk. `notepad.exe` is always a command, and so is `ping -t`.
`winver` is one if no app has that name. But `find`, like many programs for a console, is an ordinary word, so it comes after the web.

A path has to be there at once, or a quick Enter would send it to the web. But only the disks in this computer are looked at: a server that does not
answer would keep the whole bar waiting. A path that leads there is offered without a look.

A text can also say which tool it is for: `=`, `define` or `?` at its beginning, the name of the tool, or one of the buttons in the field, which only
put these in front (`core/tools.rs`). Then nothing else is looked through.

- What is calculated may be unfinished, so that the result does not come and go while somebody types: `core/calc.rs` closes the brackets and leaves out
  a sign at the end.
- Wiktionary is asked 0.4 seconds after the last key, and never by a search without the tool. `core/dictionary.rs` puts the languages of the user first.
  Often an entry only says that a word is the plural or another spelling of a second one. Then that one is looked up too, as nobody wants to know
  just that.
- The index of Windows covers little more than the folder of the user. It answers first, and `platform/files.rs` goes through everything else by hand:
  other drives, the rest of the one with Windows, programs and what they keep, and Windows itself at last. With a million files that takes about ten
  seconds and half of the processors, and ends at once with the next key or when Start closes.

## The Run box

`core/run.rs` decides what is offered for a line: what was run before, then programs that begin like it, or for a path what is in that folder. Only if
there is nothing of the kind, it looks for names that are similar. Enter takes the first offer if that begins with what was typed. Anything else would
be a guess, and has to be chosen.

What was run before is the list of Windows itself (`RunMRU`), so its own box and ours know the same. It is neither read nor written while Windows is
told not to keep track of what is started (`Start_TrackProgs`).

A line is understood as in Search. What is left goes to Windows, which knows more, such as programs that only an entry in the registry leads to. It is
asked on another thread and without a message of its own (`run::ask`). If it does not know the line either, the box says so and stays open. A folder
is read on another thread too, and while somebody types only on the disks in this computer.

The box gets lower while the list gets shorter. So its lighter part is a surface of its own that goes on beyond the panel (`views::lighter`), and the
glass cuts it wherever its edge happens to be.

## What was copied

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Pictures are saved the way they were copied, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things; what is kept for good does not count.

Pasting is a short wait rather than an action. The thing goes on the clipboard, the window from before gets the keyboard back, and Ctrl+V is only
pressed once that window has had it for a moment and *every key is up*. An Enter still held down would repeat in the other window, and in a chat that
sends the message. If the window does not come, or runs as administrator, it stays with copying, and the pill says so.

A picture counts as a screenshot if it comes from a program that takes them, or right after the keys for one. It then flies from
the pointer to its place in the pill. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back into the pill.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and hides its windows. While the file
   exists there is something to put back.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes.
3. If both die, the next start (or `smooth --restore`) finds the file.
4. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again.
5. At sign-in Smooth is there before the taskbar. There is no state to write down yet, and a made-up one would replace what the user has chosen.
   So `hide` only remembers that it is wanted, and the same broadcast makes up for it.
6. If the interface stands still, the thread of our tray host notices, which looks every two seconds. After four looks it brings the taskbar back, and
   the interface hides it again once it goes on. After two minutes it ends the program as if it had crashed, and the guard starts it again.

Whoever asks Explorer for something waits for its answer. That is what the thread `taskbar` is for: the interface only ever leaves a
request there and goes on, even if Explorer never answers. On the way out it waits two seconds, and leaves the rest to the guard.

The bar reserves its strip as an ordinary app bar, so maximised windows end above it. A bar that hides by itself reserves nothing.
When our tray host forwards an app bar message to Explorer, it re-allocates the shared `APPBARDATA` block for Explorer's process and
copies Explorer's updated rectangle back, so in-process, elevated, and third-party app bars work without spawning helper processes.

## Starting with Windows

Explorer gets to its startup entries late. On a laptop with ten of them, the first ran 46 seconds after signing in, but tasks after 11. So *Start with
Windows* is a task (`platform/logon.rs`). It belongs to one account and needs no administrator. Without being told otherwise, the Task Scheduler would
not start it on battery, would end it after three days, and would run it at the low priority of background work. Where tasks are not allowed, a startup
entry has to do. It is never both, because a second start opens the settings.

At the next start, the entry of an earlier version becomes a task, unless Task Manager has switched it off or it is about another copy.

So early, some of Windows is not there yet:

- Services for sound, players, notifications and the network may not answer. `util::patiently` asks again for about a minute.
- The wallpaper is known to Explorer only, and is asked for in the same way. Until then the bar has its colour of the last time (`accent.txt`).
- Our tray host waits for the taskbar, see below. If there is none after a minute, it has to do without.
- Weather, calendars and the like wait for a connection, five seconds at most.

## Hiding

What a screen shows of the bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- The islands are one row in the middle of the screen. A pill that comes out alone takes the middle itself, and slides to its place in the row
  if the rest of the bar follows.
- With nothing to show, the window is hidden too, so the system can hand the screen to a video or a game directly. In a game it comes back only for
  what a key opens there, a panel or a menu, and the game gets the keyboard again after that.
- The input window keeps a thread of two pixels along the edge. Touching it lights up the place at once, and 30 ms later the bar comes out
  from there. It leaves once the pointer is 80 units away.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Smooth listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest.

## Apps the bar has no room for

They are in a list of their own, which a click opens. Resting on one shows its windows in the same panel, on the side away from the bar. The panel grows
for that, and near the edge of the screen it also has to move aside. The list stays where it is all the same, to the pixel, because the pointer is on it
(`list_place` in `views/widgets.rs`). So its page is held in place on the screen, not by the glass (`views::stays`), as with the switcher.

The first previews take 0.45 seconds, as on the bar. While there are some, another app takes 0.2, because the way to them leads across other apps. They
stay while a menu is open. If the list alone fills the screen, there are none. Once every app has its place again, the panel closes.

## Moving windows

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

## Peeking at windows

Resting on a preview, or keeping Alt+Tab open on a card, leaves only that window in view. The window manager does this for the taskbar of
Windows, by a function of `dwmapi.dll` that has no name and no description (`wins::peek`, number 113). It moves nothing: the order of the
windows, the one in front and the keyboard stay as they are, and a minimised window is shown where it would be. Smooth's own windows are
excluded from it, or the previews would vanish too. The switch of Windows for it, *Enable Peek*, counts here as well.

A peek belongs to nobody: when the program that asked for it is gone, every other window stays invisible. So the guard ends it, and so
does the next start.

It begins after half a second, with Alt+Tab after 0.9, so that a quick switch never shows it, and goes from one preview to the next almost
at once. Letting go of Alt first brings the window to the front and then ends the peek, otherwise the old one would flash up in between.

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Smooth has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Smooth ends. At sign-in it waits until Explorer has its own.
The layout of those requests is not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project
(Apache-2.0) were the source.
The parser accepts any bytes without panicking.

Some programs change their icon many times a second. Only the pictures that differ are taken over, and nothing is painted for an icon that is not
on show.

The number on the button of a chat program comes another way. `ITaskbarList` asks the first `Shell_TrayWnd` for the window that keeps the list of
tasks, in the property `TaskbandHWND`, and sends its requests there. Ours names a window of our own, which keeps the small picture of
`SetOverlayIcon` and passes every request on to Explorer's. A program asks for that window once and holds on to it until it is gone. So one that
was running before Smooth started may go on talking to Explorer directly, and shows its badge here after its own next start. When
Smooth ends, programs find Explorer's by themselves, and ours again with the next change of their badge.

Explorer sometimes lifts its taskbar to a layer that other programs cannot reach. Then it is the first one again, and ours cannot get in front. So the
property of Explorer's taskbar names our window too, and what it had is noted beside it in `SmoothRealTasks`. It is put back when Smooth ends, or by
the guard when it could not.

Apps from the Store give their number to Windows instead, which keeps it in the list of its notifications (`platform/badges.rs`). That list is looked at
only after it has changed.

## Mobile data and airplane mode

Windows lists several connections for one modem, and the one in use is often the one without a name. `core/mobile.rs` sums them up. The name is that of
the provider: Windows may name the connection after the number of the SIM, which should not be on a bar that others see. Nothing announces a
change of the signal, so it is read once a minute while the bar is on screen, and whenever quick settings open.

Windows does not know which carriers a modem puts together, and with some modems not even the cell. So the page about the network asks the modem
itself (`platform/cellular.rs`). Those by Qualcomm speak QMI, and Windows carries that to them for any program, without special rights. For each look,
the modem hands out a number, answers three questions and gets the number back, whatever the answers were, because it only has a few of them.
`core/cellular.rs` does the talking and puts the answers together: one lists the carriers, another one how well each cell is heard. The numbers of its
messages are those of libqmi. Other modems are asked through Windows, which tells the cell but no carriers that are added to it.

What the modem says is in memory that belongs to the answer of Windows. Read after that had been let go, 3 of 60 answers were nothing but zeros, so the
answer is kept until all is copied. If Smooth is ended in the middle of a look, the number it was handed stays taken until the modem starts anew.

A look takes a quarter of a second. It is repeated every two seconds while the page is open, and there is one when the page before it opens, so that it
opens in its final size. The levels are those of the modem. The bars, which Windows works out in its own way, may not agree with them.

An adapter can have many addresses. The page shows the two Windows would go online with through the modem, also while something else is in use. TA is the
time a signal takes to the mast and back. The modem counts it in millionths of a second and phones in steps of their own, so the unit is written behind
it. Near a mast it is 0 or 1.

Airplane mode is a value in the registry, which is watched. It only changes when somebody wants it to, so the pill speaks without waiting for a window
of Windows. There is no public switch. `platform/net.rs` uses the one behind the quick settings of Windows, which is not documented. If a
version of Windows should not have it, the tile goes back to what the registry says.

## Signing in to Wi-Fi

Windows has a profile for every network it can join. For the ones of companies and schools, `core/wifi.rs` writes it the way Windows does (PEAP with
MSCHAPv2). The profile is for everybody who uses the computer. Windows keeps the name and the password apart from it, for the one who has typed them.
Others, such as the makers of geteduroam, have found that it does not work the other way round.

No network is trusted unasked. The profile tells Windows to check who is at the other end, and to ask when it does not know them. That question is up
to Windows: there is no documented way for a program to hear that it is being asked, or to answer it. So `platform/net.rs` only waits for the end. If
that has not come after five seconds, the list says that Windows may be waiting, and a button opens the list of Windows, which is where it asks such
things. It says "may", because bad reception can take as long. If it does not work, a new network is forgotten again, so a wrong password does not
stay. A saved one stays, for it holds whom to trust. Only its name and password are replaced, and Smooth asks for them once they have failed.

Windows also says which networks have Passpoint, and lists them once for each provider that gets somebody in. Smooth makes one of them. It takes the
provider in use, or else one whose own network this is, before one that is only a guest there. They are joined by the name of the profile, because the
profile of a provider does not know what the network is called. A new one gets a profile for itself, with TTLS, which is what Passpoint has for names
and passwords. The name goes out only once the connection is encrypted. Before that, everybody around can read along, and the network hears no more
than `anonymous@example.com`, which is enough to find the provider.

## Mobile hotspot

`platform/hotspot.rs` uses the public interface of Windows, which any program may do without special rights. Nothing announces a change, so there is a look
whenever quick settings open, and every three seconds while the page is open. It takes up to 0.4 seconds, on a thread of its own. The switch moves at
once, and a look from before the click no longer counts.

Whether it works depends on the connection to be shared: a provider may forbid it for the modem, and Wi-Fi is still fine. So the tile stays, and its page
says what is in the way. Only a computer that will never be able to has no tile. Windows does not say whether a new name or password reaches a
hotspot that is on, so it goes off and on again for them. The password can be read on the page, as in Windows, because somebody has to type it elsewhere.

While it is on, phones get in with a QR code. `core/qr.rs` makes it, without a dependency, for little of the standard is needed: bytes in the nine
smallest sizes, which is enough for the longest name with the longest password. It takes the smallest size that will do, because large dots can be read
from further away, and fills the room that is left with protection against misreading. The text is `WIFI:T:WPA;S:name;P:password;;`, with a backslash
before signs that mean something there. If only WPA3 gets in, it says `SAE`, as Android does for a hotspot of its own. The dots are whole pixels, and dark
on white in the dark theme as well, with an edge of at least four dots around them. Readers want all of that. The whole section with the code grows out
of nothing when the hotspot goes on, and shrinks into it when it goes off.

## Battery and chargers

Health, cycles and what flows in or out come from the driver of the battery (`platform/charge.rs`). What it does not know is left out, so the page is
as long as there is something to tell. It is not asked for its serial number.

The library that Microsoft describes for USB-C ports, `UsbPmApi.dll`, is for administrators. Below it, Windows has an interface for its own tools that
answers everybody, but is not documented. Two of its questions are used, how many ports there are and how one is doing. It has others that switch the
roles of a port, and those are never sent. An answer counts only if it has the size that is expected and every value in it means something. If a
version of Windows changes it, the ports are missing and the rest stays. The voltages are written as in the standard for USB Power Delivery, which
`core/charge.rs` takes apart.

Who made a charger is unknown to Windows, and one with a round plug says nothing at all.

Windows does not tell when hardly anything reaches the battery either. So the driver is asked once a minute, but only while the computer is plugged in,
the battery is not nearly full and the screen is on. `Drip` in `core/charge.rs` decides: less than 3 W for about two minutes is slow, and it is over from
4 W on, so that it does not change its mind all the time. A battery that is not being charged at all does not count, since Windows and some makers stop
at 80 % on purpose. One that loses charge at the plug does. It is told once each time the charger is plugged in.

## Thunderbolt and USB4

Windows lists every router as a device: the one in the computer, and one for each thing that is connected. Their maker, their speed and the number of
screens are properties of these devices. Those are not documented, but *USB4 hubs and devices* in the settings of Windows shows the same.
`platform/thunderbolt.rs` reads the list, and `core/thunderbolt.rs` makes a tree of it.

Windows does not know which controllers may be called Thunderbolt, nor with which number. So Intel's are recognised by their ids, which are those in the
driver of Linux and in the [list of PCI ids](https://github.com/pciutils/pciids). All others are called USB4.

Older computers with Thunderbolt 3 have a driver by Intel, which keeps to itself what is connected. Their controller may only be there while something
is, and so is the icon.

*Memory access protection* is what the tool *System Information* calls Kernel DMA Protection.

When something is plugged in, Windows only says that the devices have changed. The list is read then if quick settings are open. While one of the two
pages is open, it is read every two seconds, because speeds and voltages change without a word.

## Weather that follows the computer

`platform/location.rs` asks Windows where the computer is, and `core/place.rs` decides what to make of the answer. Windows could also tell by itself
whenever it has moved, but would have to look all the time for that. So it is asked: together with the weather every half hour, four seconds after the
network has become another one, eight seconds after a standstill, and ten minutes after a journey, which may not be over yet. If Windows does not know,
it is asked again after a minute, then after two, four, eight and sixteen.

A computer is never found at quite the same point twice. So what is nearer than three kilometres, or nearer than the answer is exact, is no journey.
If Windows has lost the place, the last one is still the best guess. The weather of the old place stays until that of the new one is there.

Others get the coordinates with two decimals, which is about a kilometre: Open-Meteo for the weather, and Photon, a service of komoot with the data of
OpenStreetMap, for the name of the town. It is asked once for every place, and once more with the next weather if it did not answer. Until then the title
is *Current location*. Photon speaks only a few languages, so the search for towns, the one behind the settings, says how the user calls the town
(`Spot::inside` picks the right one of that name). Neither the place nor its name is written to the disk.

The service of OpenStreetMap itself (Nominatim) would know more languages, but asks programs not to use it like this.

Whether Windows allows it can be looked up without making it ask (`AppCapability`). It asks the user only when they have just switched this on, and once for
each program. If the answer was no, there is no weather, and the settings say why. While they do, and for five minutes after, there is a look every three
seconds: the user may be in the settings of Windows to change that.

## Calendars

Events come from three places, one after the other: the calendar of Windows, a Google account, and addresses. Each sends its own list, and
`State::events_from` makes one of them. The same event in two of them is shown once.

The calendar of Windows (`platform/calendar.rs`) is open to programs that are not from the Store without a question. If it does not open, the settings
lead to the page of Windows that may be the reason.

Google wants every program to have a key. One for everybody would have to be checked by Google, and anybody could read it out of the program. So
everybody makes one, which is for one account and needs no check. `core/google.rs` knows what to ask for and what the answers mean, and
`shell/google.rs` does it, the way Google describes for programs on a computer:

- The page to sign in on opens in the browser of the user. It leads back to a port of this computer that is open until then, for five minutes at
  most. Only what comes with the right `state` is listened to, and the code that it brings is of no use to anybody who does not know the number behind
  its sum (PKCE).
- Smooth asks for `calendar.readonly` and nothing else.
- `google.key` holds the key and the sign-in, locked up by Windows (DPAPI), so that a copy of the file is worth nothing on another computer or to
  another user.
- If the sign-in has ended, Home says so, and what was known stays. If Google cannot be reached, only the latter happens.
- Whoever signs in, stops or disconnects takes a new number (`TURN`). An answer that was asked for under an older one is dropped.

Requests to Google carry a pass, so they are not redirected (`web::converse`).

## GitHub

`core/github.rs` knows what to ask GitHub for and what the answers mean, `core/repos.rs` reads what Git writes down, and `shell/github.rs` puts the two
together. Without the island on the bar nobody signs in for it. While the screen is off or a game is running, only the contributions are looked at, once an hour.

**The account.** GitHub Desktop, the Credential Manager of Git and the GitHub CLI keep their tokens in the Credential Manager of Windows, each under a name
of its own. `platform/vault.rs` reads what is under these names and nothing else. The token is read anew for each question and forgotten afterwards. It is
never written down, and goes only to `api.github.com`. If GitHub does not take it, its SHA-256 sum is remembered until the program ends, so that it is not
tried again, and the next one gets its turn.

- One question in GraphQL brings the name, the contributions of a year and the newest pull requests: every five minutes, and every minute for ten minutes
  after a push, when somebody may open one.
- Notifications are asked for every minute, or less often if GitHub wants that (`X-Poll-Interval`), and with the time of the last change, so the answer is
  mostly that nothing has changed. After five minutes without a key or the pointer nobody asks.
- What is in the first answer is not news. After that, what is newer than everything before is (`Heard`).

**Commits and pushes** happen on this computer, so GitHub need not be asked. Git writes every change of a branch into a log. To be told about changes in
these folders one has to keep them open, and then Windows refuses to rename or delete the repository. So `platform/repos.rs` looks at the size and the time of the logs
every three seconds: in the eight repositories something has happened in last, and in the others every half minute. This happens on a thread of its own.
A new line in the log of `HEAD` can be a commit, and `update by push` in that of a remote branch is a push. Second trees of a repository have a `HEAD` of
their own.

How many commits wait cannot be read from the logs after a merge or a rebase. Git itself is asked, once after a commit
(`git rev-list --count HEAD --not --remotes`), and is not allowed to go online for that. Newer versions of Git can keep branches and logs in tables
(`reftable`), which only Git reads. There it is asked for the log too, whenever the list of the tables has changed.

Git should not be used in a repository one does not trust, such as one out of an archive: its settings can lead Git to other files and to other computers. So it is
only asked where somebody has used it since Smooth has first seen the repository, and never where the settings lead elsewhere (`Repo::harmless`). There the
lines of the log are counted instead, and with tables nothing is told.

Repositories are looked for in the folders of the user, five levels deep, and on the disks of the computer, three levels deep. This is done again every
ten minutes, and beside those that are known as soon as something changes there. What is hidden or would have to be fetched from a cloud first is left out. Only repositories with a
remote on github.com count. Names in their files become parts of paths, so only what Git allows as a name gets through, and no path leads to another computer.

## Limits and faces

Plan limits are read, never asked for. `core/usage.rs` turns each source into the same accounts: the files T3 Code refreshes in
`~/.t3/caches` (only the limits; the rest of those files is left alone), the sessions Codex writes down, what Claude Code hands to its status
line, the history the Claude app keeps of its percentages (without when they start over; that is taken from another reading if one knows), and files or addresses in a format of our own. The same account from two sources is one account, with the newer numbers. An
account T3 Code has not refreshed for a day longer than the others is a leftover and is not shown. Numbers, bars and rings say what is left, unless the settings ask for what is used.

They are read again every minute, or as seldom as the settings say, and whenever the panel opens. Without the island only the notifications need them, and
then ten minutes are soon enough. An address is asked every five minutes at most. *Refresh now* reads everything at once, addresses too. It cannot make
another program write down newer numbers.

The agents of T3 Code come from its database, `userdata/statev2.sqlite`. It is opened read-only and only for the length of one query (3 ms on a
database of 1.2 GB), because T3 Code replaces the file when it tidies up, and only after its write-ahead log has changed. The query asks for
titles and states, never for messages. `core/agents.rs` decides what they mean, by the rules T3 Code applies itself. A database this does not
understand is the same as none.

Windows gives other programs the words of a notification but not its picture, and asking Windows for the list makes `WpnUserService` rewrite
`wpndatabase.db` on every call. Smooth therefore watches the size and time of `wpndatabase.db` and its write-ahead log (`core/looks.rs`), and
reads active toast notifications straight from `wpndatabase.db` read-only with the SQLite that comes with Windows. The WinRT listener is kept
for permission checks, removing or clearing notifications, and as a throttled fallback if the database cannot be read. If reading the database
ever stops working, the icon of the app is shown instead.

The same text can say where a click leads. An address that anybody can open is opened; what only the sender understands is not guessed at, and the app
comes forward instead. A message never puts a window away, as a click on the icon does.

The picture beside your name in Start is the one of your Windows account. Windows keeps it in several sizes, and in the registry where they are
(`AccountPicture\Users`). It is looked up each time Start opens, because nobody says when it has changed.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to *Installed apps* in the settings of Windows.

Packages are removed by Windows directly, games by Steam, and the rest by their own uninstaller. Quite a few of those ask nothing, so Smooth does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Updating

`shell/update.rs` does it, `core/release.rs` reads what GitHub says. Smooth looks for a new version 40 seconds after it starts and every six hours, and tells about each
version once. It never installs anything by itself.

A release counts if it is neither a draft nor a preview, its number is higher, and it has a file `smooth.exe` in this repository with a
SHA-256 sum. The sum is the one GitHub works out for every uploaded file, and nothing is run before it matches. It guards against a broken download, not
against somebody who can publish releases here; that would take a signature.

A running program cannot be overwritten, but it can be renamed. So:

1. The download goes next to the program as `smooth.new.exe`, and has to answer `--version` with `Smooth x.y.z`, the version it was announced as.
   A file for another processor, or one that a virus scanner took away, fails here, while nothing has changed yet.
2. The program is renamed to `smooth.old.exe`, the new one to `smooth.exe`.
3. `smooth.old.exe --handover` waits for the running copy to end, starts the new one and watches it for 20 seconds. If it ends badly or has no
   windows by then, the names are changed back, the old version starts, and says what happened.
4. The new copy deletes `smooth.old.exe` once that is over.

So two things have to stay as they are, because older versions rely on them: the name of the file in a release, and the answer to `--version`.

GitHub answers “not found” for a repository that is not public. In that case Smooth asks `gh`, GitHub's own command line tool, if it is installed;
it signs in by itself, so Smooth needs no token for this.

## Files

In `%LOCALAPPDATA%\Smooth` (or the folder in `SMOOTH_HOME`):

| | |
|---|---|
| `config.toml` | settings; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | your data |
| `stash` | the pictures that were copied |
| `calendars` | what was in each calendar the last time |
| `google.key` | the key for Google and the sign-in, locked up by Windows |
| `taskbar.txt` | there only while the taskbar is hidden |
| `timer.json` | there only during an update: the timer that was running |
| `update.json` | which version ran last, and which one you have been told about |
| `accent.txt` | the colour of the desktop picture, for the next start |
| `claude.json` | the last plan limits Claude Code reported |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Trying things

- `smooth --try` starts beside the taskbar and takes no keys.
- `smooth --render <view> out.png [light] [pl|ru] [scale=1.5] [wall=picture.jpg] [face=picture.jpg]` paints one view with made-up data and no window: `bar`, `home`,
  `month`, `notes`, `start`, `start-folders`, `start-apps`, `start-grid`, `start-letters`, `search`, `search:notepad.exe`, `search:define harbour`, `search:? report`, `run`, `run:cm`, `run-chosen`, `clips`, `clips-pictures`, `shot`, `quick`, `outputs`, `mixer`, `wifi`, `wifi-login`, `wifi-asks`, `wifi-passpoint`, `mobile`, `cellular`, `hotspot`, `hotspot-edit`, `hotspot-save`, `hotspot-tile`, `hotspot-barred`, `airplane`, `battery-charging`, `battery-below`, `battery-slow`, `battery-slow:alone`, `github-told:push`, `battery`, `battery-used`, `battery-adapter`, `thunderbolt`, `thunderbolt-none`, `input`, `methods`, `sound`, `weather`, `weather-here`, `place`, `place:refused`, `windows`, `apps`, `apps-windows`, `switcher`, `settings-look`, `widget-ai`, `pill-timer`, `update`, `updating`,
  `menu-system`, `pill-idle`, `pill-dot`, `bar-apps:18` (with so many apps)…
- `smooth --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`. Pictures and the film are put together from these.
- `SMOOTH_HOME` is the data folder. Two copies with different folders can run at once.
- `SMOOTH_SCREEN=1` uses that monitor only, counted from 0; `1,2` uses both. `SMOOTH_TEST=1` is for automatic checks: the program takes neither the focus nor the clipboard.
- `cargo run -p smooth-platform --example probe -- <part>` prints what the platform layer sees.

## Left out on purpose

- An assistant to chat with: not before 1.0. It needs keys, a renderer for answers, and a good reason to be in a shell.
- Updates that install themselves: a shell should not restart in the middle of something.
- Replacing Win+Tab and virtual desktops: Windows has no public interface for them.
