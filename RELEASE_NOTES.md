Free presentation software for live events: songs, slides, scripture, video and stage screens on as many displays as you have.

**Download**

- **Windows 10 and 11:** the file that ends in `setup.exe`. It isn't signed yet, so Windows may warn about an unknown publisher: choose More info, then Run anyway.
- **Ubuntu 24.04, Debian 13 and newer:** the `.deb` file. Install it with `sudo apt install ./` and the file's name.
- **macOS 12 and newer, Apple processors:** the `.dmg` file. If it isn't below yet, it is still being built. It isn't signed either: when macOS refuses to open Lucerna, go to System Settings, Privacy & Security, and choose Open Anyway.

If you have Lucerna already, it can update itself: open the menu under the name of the run of show.

**Still actively developed.** New versions come out often, and some basic features may still move or change. Go through a rehearsal with a new version before you use it in a service. Your songs and runs of show open in newer versions.

**New in 0.2.14**

- Folders in Library, Media and in Prepare's Media tab show the folders inside them, and search looks in those too.
- A new run of show asks for its name right away.
- Confetti and other visual effects can go back to their original colors: choose Original in the color menu.
- F9 shows how smoothly each output plays a video, by the output's name, and says when no output is showing it.
- Small laptop screens: the list of pages in Library and Setup shows only icons in a narrow window, and nothing runs off the edge in Outputs, Timers, Messages, Actions and Prepare anymore.
- Right-click a presentation to make a copy of it, or a video, picture or song in Media to play it now.
- Titles, buttons, icons and spacing are the same on every page. Displays are listed with their number first, and addresses have a copy button.
- Fixed: after an action, timer, light scene or playlist was deleted, a new one could take its place on slides that still pointed to the old one.
- Fixed: looking for a light could undo a scene started right after.
- Fixed: Planning Center could ask to sign in again for no reason.
- Fixed: an old message about live captions stayed after the problem was solved.
- The macOS download is back; 0.2.13 had none.

**New in 0.2.13**

- One picture on several projectors: in Outputs, Slices and blending, pick how many projectors stand side by side. Set how much they overlap with a test grid on the screens, and Lucerna fades the edges so they look like one.
- Parts of the picture on an LED wall: cut an output into slices and place each one where the wall's controller expects it, by dragging or in pixels. Slices of one output can be on different displays.
- Slides that follow a recording: in Present, click the timer button above the slides, choose the recording and press Record, then change the slides as usual while it plays. From then on Lucerna shows each slide at the same moment. Click a time under a slide to type another one. Songs found online with line times can use those.
- Words over a camera in a video switcher such as an ATEM, without extra hardware in the computer: turn on Fill and key in Setup, Add-ons. Each output in Outputs can then send its key, the same picture in white on black, to a second display. Slides leave out their backgrounds there unless you want them.
- Outputs over the network with NDI®: turn on NDI in Setup, Add-ons, and each output in Outputs can be sent to OBS, vMix, video switchers and other computers. It doesn't need a display, and with a see-through background the others can lay the words over their cameras. NDI's own free software has to be on the computer; Lucerna shows where to get it. Sound isn't sent yet. NDI® is a registered trademark of Vizrt NDI AB, [ndi.video](https://ndi.video).
- The same with OMT (Open Media Transport), the open alternative to NDI: turn it on in Setup, Add-ons. Nothing else has to be installed. vMix 29 and OBS with OMT's plugin can take part. It needs a processor from about 2015 or newer.
- Cameras and computers that send NDI or OMT, and cameras on a Blackmagic device: they are listed in Library, Media, under Cameras and screens, and can be a slide's background or play on their own. Only their picture comes in, not their sound.
- Outputs on a Blackmagic DeckLink card or UltraStudio: turn on Blackmagic output in Setup, Add-ons, then pick the device and its signal at each output in Outputs. A device that can give a key puts the words on one connector and the key on the other. It needs Blackmagic's own free Desktop Video software. This is not tested with a real card yet, so please tell us how it goes.
- Audio effects: turn them on in Setup, Add-ons, and each strip and mix on the Sound screen has an Effects button. It opens an equalizer with dots to drag, a compressor and a limiter. Changes are heard at once, without clicks or delay.
- Timecode: slides and actions can follow the clock of a recorder, a playback computer or a lighting desk. Turn it on in Setup, Add-ons, and pick the audio input its cable (LTC) is plugged into, or MIDI timecode. In Present, click the timer button above the slides, turn on Follow the timecode and record or type when each slide comes on. An action can run at a timecode too. The Timers list shows the code and has a button to stop following. You can always go to another slide yourself.
- Lighting (DMX): send scenes to stage lights over the network, as sACN or Art-Net. Turn it on in Setup, Add-ons, then name your lights and make scenes in Setup, Lights. Go to a scene from Actions in Present, or put it in an action, on a slide or on the calendar. Let go hands the lights back to a lighting desk. This was tried against another DMX program, not with real lights yet, so please tell us how it goes.
- Works with Planning Center: turn it on in Setup, Add-ons, and sign in on Planning Center's own page. Then make a run of show from a plan in Services, and update it when the plan changes. Songs you don't have yet come with their words, and videos and pictures attached to the plan too if you want them. Lucerna only reads; it changes nothing there. This is the first version with it, so please tell us how it goes.
- Chords for the band: turn on Chords in Setup, Add-ons, and give the band's output the layout Words with chords. In Prepare, Words, the button with the note shows a song's chords among its words: type them, or paste a chart with the chords above the words. Pick the key to play in and a capo under Song details. Songs from ChordPro, OpenSong, OpenLyrics, Quelea, VideoPsalm, OpenLP, FreeShow and Planning Center files bring their chords along; import a song again to get them. Phones and tablets that open the stage page in a browser can show them too.
- Questions and polls: turn them on in Setup, Add-ons. People scan a code on the screen and send a question or vote on their phones; there is nothing to install and no account. The phones have to be on the same network as Lucerna. Questions wait under Messages in Present until you show one. A poll's results grow on the screens as votes come in, or appear when you close the voting. An action can open a poll too.
- Live captions: what is being said appears as text on the screens, in English, Spanish and other languages. Turn them on in Setup, Add-ons, download the speech recognition once (about 490 MB), pick the audio input and try it there. Then start and stop them under Messages in Present, or with an action. Your computer does the work itself, without the internet, and the sound is not sent anywhere. Some words will be wrong, names most of all, and it takes a fairly quick processor.
- Visual effects: turn them on in Setup, Add-ons. Snow, rain, confetti, embers, bubbles, light spots and stars, with their own amount, size, speed and color. Make one an overlay to put it over everything with one click (Library, Templates, Overlays, New overlay), or put it on a slide with Insert, Effect.
- Less work for the computer: while a video plays or a timer counts, only the parts of the operator window that change are drawn again. F9 also shows how long each window takes.
- Lucerna in Spanish: in Setup, Appearance, pick the language, or leave it on the computer's own. Songs, slides and names stay as they were written. The Spanish is a first version that no native speaker has checked yet, so please report anything that reads wrong. Messages that come from equipment or from Windows can still be in English.
- Draw, point and zoom from a phone or tablet: the speaker sees the live slide there and draws on it, points at it, or zooms with two fingers, and it shows on every screen at once. In Present, click the pen above the previews, then the code beside Done, and scan it. Nothing has to be installed; the phone has to be on the same network.
- Web pages in Library, Media: the address is under the preview, and a click changes it. Give pages tags and pick a tag to see only those. They can be rows in the run of show, like videos: use Add to run of show, or the + in Present under Media.
- YouTube and Vimeo videos have the same progress bar as other videos: see how far it is, go to another place, and loop it.
- Lessons.church: read what the leaders say and do before you download a lesson. Words that come before the first video were left out and now come along. Some plans there are only a video.
- Pexels gives out no new keys for now, and Lucerna says so. A key you have already keeps working, and Pixabay has free pictures and videos too.

**New in 0.2.12**

- Profiles: limit what each volunteer can change on this computer. In Setup, Profiles, make one and turn on what it can do besides running the show: change slides, the sound, turn outputs on and off, set outputs up, or set up Lucerna. A button at the top right changes between profiles, and full access can ask for a PIN.
- A metronome for the musicians. It is a sound button: in Present, open Sounds and click Add metronome. It has its own strip in the mixer. You pick the mixes it is heard in, so it can go to the in-ears only. It takes the tempo of each song that comes on the screens, and actions can start and stop it.
- Pick the font new text starts with: Setup, Appearance. Any font installed on the computer can be it.
- Tables: a double-click on the line beside a column makes that column as wide as its words, and leaves the others as they are. The same on the line below a row fits its height. The button for the design's color says what it colors.
- Tables: Enter goes to the cell below, and Shift+Enter or Alt+Enter starts a new line in the cell.
- A right-click in the slide editor opens a menu with the tools used most for what is there: words, tables, pictures, charts, shapes or the slide itself.
- The clock at the top right stays visible at every window size.
- Find pictures and videos online: in Library, Media, click Find online. Pixabay and Pexels each want a free key of your own; Lucerna shows how to get one. What you pick is downloaded, so it plays without the internet.
- Free lessons for children, youth and small groups from Lessons.church, in the same window. A lesson becomes a presentation with its videos and pictures, and what the leaders say and do is in the stage notes.
- YouTube and Vimeo videos: in Library, Media, Web pages, paste the link. The video opens in its own player, without the page around it. Shared slides on Canva and Google open the same way, with buttons in Present to turn the pages.
- Draw on what is on the screens, point at it, or zoom in: in Present, click the pen above the previews. A pen, a highlighter, an eraser, a red dot that follows the mouse, and zoom with the mouse wheel. It all goes away with the slide.
- Take a run of show to another computer: click its name at the top left, then Export for another computer. One file has its songs, presentations, templates, layouts, overlays, actions, timers and the rest, its pictures, and its videos and sounds if you turn that on. A punch list, also saved as a PDF, says what the other computer still needs, such as a font or an output with the right name. Over there, open the file with Open a file. Lucerna shows first what it will add, and nothing you have there is changed.
- Export takes the place of the sync between computers from 0.2.10, which could miss things without saying so. The files that were synced stay where they are.
- Songs have a tempo, next to the key. It is read from imported songs that have one.

**New in 0.2.11**

- Tables are typed in right on the slide: click a cell and type, press Tab for the next one. A Table tab has designs, heading, total and banded rows, borders, fill, merged cells, and the size of rows and columns. Drag a line to move it, and double-click it to fit the words.
- Select a few cells to give their words another font, size, color or alignment, or to copy them.
- A light theme for Lucerna's own window: Setup, Appearance. It can also follow the computer's setting. The screens in the room look the same in both.
- Every text box on a slide has a name, such as Main text, Title, Text 2 or Weather, and you can change it. A box on a layout shows the text box with the name you pick, and stays empty on slides without one. "Current and next words" shows Main text, so the weather and other boxes stay out of it. A layout you made yourself keeps showing all text boxes until you pick a name under Text from.
- Type { to see all the variables in a list that scrolls, the weather ones too.
- The background tools have names beside them, and Rotate is in one place: the Format tab.
- F9 also shows how the whole video played, not just the last second.

**New in 0.2.10**

- The tools for designing slides, templates, layouts and overlays are in tabs beside the name: Home, Insert, Slide, Animations, Format and View. Position, size and rotation are there too.
- Cut, copy and paste in the toolbar, for words and for anything on a slide. Paste as plain text takes on the look of the box you paste into.
- Type { in a text box to pick a variable from a list.
- While you type, you see all your words, also what doesn't fit into the box.
- Fold away the left side of Prepare for more room.
- Add a video or picture from your media to a run of show: click + and choose Media, or right-click the file in Media.
- Misspelled words are underlined while you type. Right-click one for other spellings, or to add it to your dictionary. Turn it off in View, Spelling.
- Tables and charts on slides: type the cells, paste them from a spreadsheet, or have them follow a CSV file or a Google sheet.
- The weather on slides: pick a town once, and {Temperature}, {Weather} and more follow it.
- Songs found online: Lucerna uses the pauses between lines to find the parts, and says so when it assigned verses and choruses itself. A chorus that comes back with a few other words is called a chorus too.
- F9 shows how a video plays in Lucerna's own window too, with a button to copy the numbers.
- "Put the original back" is always in the menu of a layout that comes with Lucerna.

**New since 0.1.0**

*Running the show*

- Turn each output on or off under its preview, and right-click a preview to give that output another layout.
- The Mixer opens from its button and from every meter, and sets where each source plays.
- What is on the screens stays there while you change slides, layouts and messages. "Update screens" puts the changes on.
- Right-click a row of the run of show for a menu.
- Actions and playlists in the run of show run when you get to them with Next.
- A Sounds tab in Present, with buttons that play short sounds.
- Save a run of show, song or presentation as a PDF, to print or send.
- Give a slide things to do when it comes on: right-click it in Present and choose Add a step.
- The right side of Present is narrower: its tabs are icons, and only the open one shows its name.
- If Lucerna ever closes by itself, it starts again with what was on the screens.
- Find a song online: Library, New. 258 hymns in the public domain come with Lucerna, and press Enter to look for other songs on the internet. Showing those in public needs a license, such as your church's CCLI license.

*Designing slides*

- Text can have a shadow, and clocks have formats.
- Double-click a built-in layout to change it, without making a copy first.
- A toolbar with the usual formatting in groups, rulers and guides that things snap to, and places and sizes in pixels.
- Lists with sub-bullets, and columns: press Tab between a date, a time and an event.
- A text box can show a variable, such as the speaker's name or the time left of a video, and anything can show only when something is true.
- Name the layers, and give a song's credits a slide of their own.
- Rename layouts, templates and overlays from the title while you design them.
- Rotate text boxes, pictures and shapes. Rotated items from PowerPoint stay rotated.
- Text boxes can have a background, a border, round corners, padding and a text outline.
- What hangs over the slide's edge or lies beside it stays visible while you design.
- Every number can be typed.
- QR codes on slides, under Picture in the designer.
- Find and replace words in the whole library, and see which songs are saved twice.
- Slide templates have a tab of their own in Prepare, as pictures to click or drag onto a slide.

*Outputs and equipment*

- 4K video on Windows stays on the graphics card on its way to the screen, for 4K at 60 frames a second. The switch "4K video" on the Outputs page turns it off.
- Web pages on outputs and SongSelect Lyric Videos work on macOS 13 and newer too.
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

- 4K video isn't smooth on macOS and Linux yet. 1080p is.
- On macOS and Linux Lucerna has been tried much less than on Windows.

Please report problems on the [Issues page](https://github.com/nilber79/lucerna-presenter/issues). If Lucerna closed by itself, add the newest file from the "Crash reports" folder of its settings.
