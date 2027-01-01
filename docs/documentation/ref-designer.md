---
title: Slide designer
description: "Reference for the slide designer in Lucerna Presenter: every tab, button and property of text, pictures, shapes, backgrounds, animations and transitions."
---
The designer edits slides, templates, layouts and overlays, all with the same tools. It is in **Prepare**, under **Design**.

![The slide designer](img/designer.webp)

The tabs are at the top, the slide is in the middle, the layers and the properties of what you selected are at the right, and all slides are in a row at the bottom. The line at the very bottom says what you can do at the moment.

Sizes and places are counted on a slide 1920 pixels wide and 1080 high, whatever the size of the real screen.

## Select and move

| Do this | Result |
| --- | --- |
| Click something | Selects it |
| <kbd>Shift</kbd>+click | Selects one more thing |
| Click in a text box | Puts the cursor there, to type |
| Drag | Moves it. It sticks to guides, edges and other things. |
| <kbd>Alt</kbd> while dragging | The opposite of the Snapping setting, for that one drag |
| Drag a corner or an edge | Changes the size |
| Drag the round knob | Turns it |
| Arrow keys | Move it by 1 pixel, with <kbd>Shift</kbd> by 10 |
| <kbd>Esc</kbd> | Leaves the text box, and then selects nothing |
| Right-click | A menu with what fits the thing |

You can park things beside the slide. They don't show on the screens.

## Home tab

With a text box selected, these change all of its words. With some words selected, they change only those.

| Group | Tools |
| --- | --- |
| **Undo** | Undo and redo |
| **Clipboard** | Paste, cut, copy, and paste as plain text, which takes the look of the box |
| **Font** | Font, size, larger, smaller, bold, italic, underline, color, outline, shadow, clear formatting |
| **Paragraph** | Bullets or numbers, sub-bullets, alignment from left to right, alignment from top to bottom, line spacing |
| **Box** | Background color, border, and the button for opacity, round corners and padding |
| **Arrange** | Order, groups and alignment, as in the [Format tab](#format-tab) |

| Setting | Range |
| --- | --- |
| Text size | About 9 to 1080 pixels |
| Line spacing | 0.60 to 3.00. The default is 1.25. |
| Width of the outline | 1 % to 20 % of the text's size |
| Distance of the shadow | 1 % to 50 % of the text's size |
| Width of a border | 1 to 216 pixels |
| Round corners | 0 to 540 pixels |
| Padding | 0 to 324 pixels |

A color is picked from the palette, or typed as `#rrggbb`.

## Insert tab

| Button | Adds |
| --- | --- |
| **Text box** | A box to type in |
| **Variable** | Words that change by themselves. Typing <kbd>{</kbd> in a text box opens the same list. |
| **Clock** | A clock or a date. In layouts and overlays, the group **Live** has [more boxes](ref-live-content.html#live-boxes). |
| **Picture** | A picture file. You can also paste one. |
| **QR code** | A code for a web address or any text |
| **Table**, **Chart** | See [Tables and charts](ref-live-content.html#tables-and-charts) |
| **Weather** | See [Weather](ref-live-content.html#weather) |
| **Rectangle**, **Rounded**, **Ellipse**, **Line** | A shape |
| **Effect** | Snow, rain and more, with the [Visual effects](ref-add-ons.html#visual-effects) add-on |

## Slide tab

| Control | What it does |
| --- | --- |
| **Background color** | The color behind everything |
| **Video or picture** | Puts a file, camera or web page behind the slide. For a song, behind all its slides. |
| **Remove** | Takes the background away |
| **Gradient and playback** | Opens the [background's settings](#background) at the right |
| **Transition**, **This slide** | How this slide takes over: **As the presentation**, **Cut**, or a fade of 0.2, 0.3, 0.5, 0.8, 1.2 or 2 seconds |
| **Transition**, **Every slide** | The same for the whole presentation. **Output's own** leaves it to each output. |
| **Next slide after** | Goes on by itself after a time. Empty is off. |
| **Next slide when it ends** | Goes on when the video or the sound ends |
| **Play sound** | A sound that starts with the slide |

The transition set for one slide counts first, then the one for the presentation, then the output's **Between slides**.

## Animations tab

Select one thing on the slide first.

| Setting | Values |
| --- | --- |
| **Comes in with** | **None**, **Fade in**, **Rise**, **Drop**, **From the left**, **From the right**, **Wipe** |
| **Duration** | 0.1 to 10 seconds |
| **Delay** | 0 to 60 seconds |
| **Preview** | Plays it here |

Animations start when the slide comes up. They can't wait for a click. For that, use two slides.

## Format tab

| Group | Tools |
| --- | --- |
| **Box** | Fill, border, opacity and corners |
| **Arrange** | Bring to front, forward, backward, send to back, group and ungroup |
| **Align** | Left, center, right, top, middle, bottom, and the same distance between three or more things |
| **Rotate** | 90° to the left or the right, or any angle |
| **Position and size** | **X**, **Y**, **W** and **H**, in pixels or percent |

With one thing selected, aligning goes by the slide. With several, it goes by each other.

## Table tab

It's there while a table is selected. See [Tables](ref-live-content.html#tables).

## View tab

| Control | What it does |
| --- | --- |
| **Rulers** | Shows rulers. Drag a guide out of one. |
| **Guides** | Puts a guide down the middle or across it, or removes all |
| **Snapping** | Things stick to guides, to the slide and to each other. On by default. |
| **Spelling** | Underlines misspelled words. Right-click one for other spellings, or to add it to your dictionary. |
| **Left bar** | Shows or hides the bar at the left |
| **Fit slide** | Shows the whole slide |
| **Fit everything** | Shows things parked beside the slide too |

<kbd>Ctrl</kbd> and the mouse wheel zooms.

## Layers

The list has everything on the slide, with the front at the top.

| Control | What it does |
| --- | --- |
| Drag a row | Changes what lies over what |
| Double-click a name | Renames it |
| Lock | Keeps it in place |
| Eye | Hides it or shows it |
| Bin | Deletes it. <kbd>Ctrl</kbd>+<kbd>Z</kbd> brings it back. |

## Properties of a text box

| Property | Values |
| --- | --- |
| **Name** | Layouts find a text box by its name. **Main text** is the one that stage screens show. |
| **Shows** | **Your own words**, or a [live box](ref-live-content.html#live-boxes) |
| **Placeholder** | **No**, or what it stands for: **Main text**, **Title**, **Bible reference**, **Song credits**, **Message**, **Picture**. In a template, each slide fills this box itself. |
| **Visible** | **Always**, **When not empty**, or [depending on something](ref-live-content.html#boxes-that-show-only-sometimes) |
| **Shrink text to fit** | Makes long words smaller, so that they stay in the box |
| **Scroll** | **No**, or **To the left** with a speed, for a ticker |
| **Columns** | **Automatic**, or **Set by hand** with up to 8 tab stops. Press <kbd>Tab</kbd> between things to put them in columns. |

## Properties of a picture

| Property | Values |
| --- | --- |
| **Choose another file** | Keeps the place and the size |
| **Fit** | **Fill**, **Show it all** or **Stretch** |
| **Placeholder** | In a template, each slide has its own picture here |
| **Make it the background** | Moves it behind everything |

## Properties of a QR code

**Opens** is a web address or any text. A code needs about a fifth of the screen to be scanned from far back.

## Background

| Property | Values |
| --- | --- |
| **Color** | Any color, or none |
| **Gradient** | One of eight ready ones, or two colors of your own and a direction |
| **Fit** | **Fill** cuts off what is too much, **Show it all** leaves edges, **Stretch** changes the shape |
| **Brightness** | -90 to 100 % |
| **Contrast**, **Saturation** | -100 to 100 % |
| **Blur** | 0 to 100 % |
| **Back to the original** | Sets these four to 0 |

For a video there are also:

| Property | Values |
| --- | --- |
| **Loop** | Starts over at the end |
| **At the end** | **Keep the last picture**, **Go to the next slide** or **Clear it**. Without Loop. |
| **Start at**, **End at** | Plays only a part |
| **Sound level** | -24 to +12 dB, only for this slide |

The file itself is never changed.

## When this slide starts

Steps that run each time the slide comes up, from the top. They are the same [steps](ref-actions.html#steps) that actions have.

## Notes for the stage

Words that only the stage sees, in layouts with a box for notes such as **Current and next slides**.

## The slides at the bottom

| Control | What it does |
| --- | --- |
| A slide | Opens it. Drag it to move it. |
| **+** | Adds a slide after this one. In a song, adds a part. |
| Right-click | Duplicates or deletes the slide |

## Limits

Pictures with more than 8,192 pixels on a side are made smaller when they are shown.
