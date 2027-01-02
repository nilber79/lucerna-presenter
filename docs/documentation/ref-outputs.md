---
title: Outputs
description: "Reference for outputs in Lucerna Presenter: displays, output settings, slices and edge blending, looks and layouts."
---
The Outputs screen says what goes to each display. This page covers its group **Displays**. The group **Equipment** is on the page about [TVs, phones and browsers](ref-connections.html).

![The Outputs screen](img/outputs.webp)

## Displays

Every screen the computer sees.

| Control | What it does |
| --- | --- |
| **Show numbers on screens** | Puts a large number on each screen for a moment |
| Name | Click it to give the display a name of your own. In lists, the display's number comes first. |

Lucerna knows a display again after a restart or when it was unplugged, even if the computer numbers it differently.

## Outputs

**Audience** and **Stage** are there from the start. **Add output** makes more.

| Setting | Values |
| --- | --- |
| **Output** | Its name. Actions, looks and the API use it. |
| **On display** | The display, or **Slices and blending…** to use several |
| **Layout** | One of the [layouts](#layouts) |
| **Drawn at** | **Match the display** (default), 1920 × 1080, 1280 × 720 or 3840 × 2160. If the shape differs from the display, there is black around it. |
| **Between slides** | **Cut** (default), or a fade of 0.2, 0.3, 0.5, 0.8, 1.2 or 2 seconds. A slide's own transition comes first. |
| Switch | Turns it on or off |
| Bin | Removes the output |

With add-ons, each row has more settings: [Key on display](ref-add-ons.html#fill-and-key), [Send with NDI®](ref-add-ons.html#ndi), [Send with OMT](ref-add-ons.html#omt) and [Blackmagic device](ref-add-ons.html#blackmagic-output).

| State | Meaning |
| --- | --- |
| **On** | It shows on its display |
| **Off** | The display has the computer's own picture |
| **Opening** | It is being turned on |
| **Display lost** | Its display was unplugged. It comes back with the display. |
| **No display** | No display was chosen |

An output that is on shows black while nothing is live.

### More settings

| Setting | Default | What it does |
| --- | --- | --- |
| **Keep the mouse off outputs** | On | While an output is on, the pointer stops at the edge of its display. Windows and macOS only. |
| **4K video** | On | Sends video straight from the graphics card to the outputs, which 4K at 60 frames a second needs. Turn it off if video flickers or stays black. It counts from the next video on. |

## Slices and blending

A slice is a part of an output's picture with a place of its own. Use slices to spread one picture over several projectors, or to send parts of it to an LED wall.

| Start with | What it makes |
| --- | --- |
| **Use … projectors** | One slice for each projector, side by side, with some overlap and faded edges |
| **2**, **3** or **4 pieces** | The picture cut into equal parts on one display, for an LED wall |

Everything can be changed afterward:

| Setting for a slice | Values |
| --- | --- |
| **Name** | What the test grid shows |
| **Part of the picture** | **Left**, **Top**, **Width** and **Height**, in pixels. At least 16 each way. |
| **Display** | Where it is shown |
| **Where it is shown** | Its place on that display, in pixels, or **Fill the display** |

| Setting for all slices | Values |
| --- | --- |
| **Overlap** | How many pixels neighbors share |
| **Fade where slices overlap** | On for projectors. LED walls don't need it. |
| **Fade curve** | 1.0 to 3.0. It is the gamma of the projectors, usually 2.2. Use a higher number if the overlap is too dark, and a lower one if it is too bright. |
| **Size of the picture** | The whole picture in pixels |
| **Test grid** | Shows a grid in place of the picture, to line the projectors up. It goes away when you leave the page. |
| **Remove all slices** | Puts the whole picture back on one display |

You can also drag slices in the two drawings. The preview in Present always shows the whole picture.

## Looks

A look keeps how every output is set: on or off, its display, its layout, its size and its fade.

| Control | What it does |
| --- | --- |
| **New look** | Makes one from how the outputs are set now |
| **Use**, **In use** | Sets the outputs that way |
| **Take over** | Changes the look to how the outputs are set now |
| The arrow | Opens it, to change single outputs in it |
| **Leave as it is** | For one output: this look doesn't touch it |

Changing a look doesn't change the outputs until you use it.

## Layouts

A layout says what an output shows.

![The layouts](img/ref-layouts.webp)

| Built in | What is on it |
| --- | --- |
| **Slides** | Every slide as it was designed, with its background, messages, overlays and the timers you show |
| **Current and next words** | The song's name and place, running timers and a clock at the top; the live words, large; the next words below |
| **Current and next slides** | What the audience sees, running timers and a clock at the top; the live slide, the next slide, and the notes for the stage |
| **Timers** | All running timers, and a small clock |
| **Clock** | The time of day, as large as it fits |
| **Words with chords** | The words now and next with chords above them. With the [Chords](ref-add-ons.html#chords) add-on. |

| Control | What it does |
| --- | --- |
| **New layout** | Makes one |
| **Edit** | Opens it in the [designer](ref-designer.html). Its boxes show [live content](ref-live-content.html#live-boxes). |
| **Make a copy** | A safe start for a layout of your own |
| **Put the original back** | Right-click a built-in layout that you changed |
| **Delete** | Only for your own |
| **Used on**, **Use it on…** | The outputs that have it |

The same layouts are on the [stage screen](ref-connections.html#stage-screen) in a browser.
