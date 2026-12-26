Free presentation software for live events: songs, slides, scripture, video and stage screens on as many displays as you have.

**Download**

- **Windows 10 and 11:** the file that ends in `setup.exe`. It isn't signed yet, so Windows may warn about an unknown publisher: choose More info, then Run anyway.
- **Ubuntu 24.04, Debian 13 and newer:** the `.deb` file. Install it with `sudo apt install ./` and the file's name.
- **macOS 12 and newer, Apple processors:** the `.dmg` file. If it isn't below yet, it is still being built. It isn't signed either: when macOS refuses to open Lucerna, go to System Settings, Privacy & Security, and choose Open Anyway.

If you have Lucerna already, it can update itself: open the menu under the name of the run of show.

**Still actively developed.** New versions come out often, and some basic features may still move or change. Go through a rehearsal with a new version before you use it in a service. Your songs and runs of show open in newer versions.

**New in 0.2.8**

- Give a slide things to do when it comes on, without making an action first: right-click it in Present and choose Add a step. It can give an output another layout, clear everything else, start a timer and more, as many as you like.
- The designer's toolbar has two rows with the usual formatting in groups: text, paragraph, box, arrange and view.
- Rulers and guides in the designer: drag a guide out of the ruler at the top or left, and things snap to it.
- Places and sizes in the designer are in pixels of a 1920 by 1080 slide. Percent is still there to choose. The arrow keys move things one pixel, with Shift ten.
- The right side of Present is narrower: its tabs are icons, and only the open one shows its name.
- Columns: press Tab between a date, a time and an event, and they line up by themselves. You can also set the tab stops by hand.
- Lists with sub-bullets: Tab at the start of a line goes a level deeper, Shift+Tab goes back. Ctrl+Enter starts a new line without a bullet.
- A text box on a slide, layout, template or overlay can show a variable, such as the speaker's name.
- New built-in variables: the length of the video or music that is playing, and the time left, counting down.
- Show a text box, picture or shape only when something is true, for example when a variable isn't empty.
- Name the layers in the designer: double-click one. A layout picks a slide's text box by that name.
- A song's credits can have a slide of their own, with their own template and background.
- The layout designer shows sample text, and a line around the part that will be visible.
- Rename layouts, templates and overlays from the title while you design them.
- Rotated boxes snap to other boxes while you resize them too.
- The folder "Stage layouts" is now called "Layouts". Your layouts move over by themselves.
- Library, Templates has a Messages tab with the looks messages can have, and the Look list in Setup shows only those.

**New since 0.1.0**

*Running the show*

- Turn each output on or off under its preview, and right-click a preview to give that output another layout.
- The Mixer opens from its button and from every meter, and sets where each source plays.
- What is on the screens stays there while you change slides, layouts and messages. "Update screens" puts the changes on.
- Right-click a row of the run of show for a menu.
- Actions and playlists in the run of show run when you get to them with Next.
- A Sounds tab in Present, with buttons that play short sounds.
- Save a run of show, song or presentation as a PDF, to print or send.
- If Lucerna ever closes by itself, it starts again with what was on the screens.

*Designing slides*

- Rotate text boxes, pictures and shapes. Rotated items from PowerPoint stay rotated.
- Text boxes can have a background, a border, round corners, padding and a text outline.
- What hangs over the slide's edge or lies beside it stays visible while you design.
- Every number can be typed.
- QR codes on slides, under Picture in the designer.
- Find and replace words in the whole library, and see which songs are saved twice.
- Slide templates have a tab of their own in Prepare, as pictures to click or drag onto a slide.

*Outputs and equipment*

- Outputs and looks show all their settings in one row for each output.
- Lock the outputs, and keep the mouse off displays with an output that is on (Windows and macOS).
- Displays keep their names and outputs when Windows numbers them differently.
- Layouts are beside looks, and layouts and templates can have tags.
- Turn TVs and projectors on and off and set their input, one by one or in groups: LG, Sony Bravia, Roku, PJLink, or your own commands.
- Commands to OBS and Bitfocus Companion, and over HTTP, OSC, MIDI and the network.
- MIDI keys, pads and buttons can run the show.
- A code to scan for the phone remote and the stage screen.

*And also*

- Downloads for Windows, Linux and macOS, and a real installer for Windows.
- Choose the folder Lucerna keeps your files in.
- A new logo and icon.

**Known gaps**

- 4K video isn't smooth yet. 1080p is.
- On macOS, web pages on outputs and SongSelect Lyric Videos don't work yet, and Lucerna has been tried much less than on Windows.

Please report problems on the [Issues page](https://github.com/nilber79/lucerna-presenter/issues). If Lucerna closed by itself, add the newest file from the "Crash reports" folder of its settings.
