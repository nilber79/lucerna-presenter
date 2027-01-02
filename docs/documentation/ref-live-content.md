---
title: Variables, tables and charts
description: "Reference for content that changes by itself in Lucerna Presenter: variables, live boxes, conditions, tables, charts, spreadsheets and weather."
---
This page is about everything on a slide that fills or changes itself.

## Variables

A variable is a name with a value. Write its name in braces, such as `{Speaker}`, and the value shows there. When the value changes, every slide, message, overlay and stage screen changes at once.

Capitals count: `{speaker}` is not `{Speaker}`.

Variables also work in [commands](ref-commands.html), where they send their value.

### Your own

Make them in **Setup**, **Variables**. They can be changed there, by an action with **Set a variable**, and through the [API](api-actions.html#set_variable). A name that doesn't exist stays on the slide as you typed it.

### Built in

| Variable | Value |
| --- | --- |
| `{Music title}`, `{Music artist}`, `{Music album}` | The song that plays. Right-click a song in a playlist to correct them or to add details of your own. |
| `{Music credits}` | Title, artist and album in one line |
| `{Music length}`, `{Music time left}` | How long the song is, and how long it still plays |
| `{Media length}`, `{Media time left}` | The same for the video on the screens |
| `{Weather}` | The weather now, such as *Partly cloudy* |
| `{Temperature}`, `{Weather high}`, `{Weather low}` | The temperature now, and today's highest and lowest |
| `{Weather place}` | The place the weather is for |

They are empty while there is nothing to say.

## Live boxes

A text box can show something else than its own words. Set that under **Shows**. These are mostly used in [layouts](ref-outputs.html#layouts) and overlays.

| **Shows** | What is in the box |
| --- | --- |
| **Your own words** | What you type |
| **Live words**, **Next words** | The words of the live slide or the next one. **Text from** picks the text box they come from. |
| **Live words with chords**, **Next words with chords** | The same with chords, with the [Chords](ref-add-ons.html#chords) add-on |
| **The live slide**, **The next slide** | The whole slide, small or large |
| **What the audience sees** | The slide with messages, overlays and black |
| **Slide notes** | The notes for the stage |
| **Name and slide number** | Such as *Amazing Grace · 1 of 8* |
| **Whether the screens are clear** | A line such as *Audience: nothing showing* |
| **Clock or date** | In the form you choose |
| **Timers** | **All that run** or **Those on screen** |
| **One timer** | The one you pick |
| **Messages to this screen** | Messages for the stage |
| **Another output** | A small copy of another output |
| **Variable** | Its value |

### Forms of the clock

| Form | Example |
| --- | --- |
| Hours, minutes, seconds | 10:30:05 |
| Hours, minutes | 10:30 |
| Both with AM or PM | 10:30:05 AM, 10:30 AM |
| Both on a 24-hour clock | 22:30:05, 22:30 |
| Day | Sunday, January 3 |
| Date | January 3, 2027 |

## Boxes that show only sometimes

**Visible** decides when a box shows on the screens. In the designer it always shows.

| Setting | The box shows |
| --- | --- |
| **Always** | Always |
| **When not empty** | When its own words aren't empty. A box with a background then goes away with its words. |
| **When … isn't empty**, **is empty** | Depending on a variable or another box |
| **When … is**, **is not** | When a variable has a certain value |

## Tables and charts

**Insert**, **Table** or **Chart** puts one on the slide. **Show as** changes a table into a chart and back.

| Setting | Values |
| --- | --- |
| **Show as** | **Table**, **Column chart**, **Bar chart**, **Line chart**, **Pie chart** |
| **Cells from** | **Typed here**, **CSV file…** or **Web address…** |
| **First row has names** | The first row is a heading, or has the names in the legend |
| **Show the numbers** | In a chart, writes the numbers on it |
| **First color** | The chart's first color. The others are made to fit. |

In a chart, the first column has the names, and each column after it is a series with its own color. A pie chart uses only the first two columns.

### Cells

Click a cell and type. <kbd>Tab</kbd> goes to the next one and <kbd>Enter</kbd> to the one below. **Edit all cells** opens them as a sheet, and **Paste cells from a spreadsheet** takes what you copied in Excel, Google Sheets or another program.

A table can have up to 60 rows and 12 columns.

### Cells from a file or the web

| Source | What you need | Looked at |
| --- | --- | --- |
| CSV file | A file with the cells parted by commas, semicolons or tabs | Every 2 seconds |
| Web address | The address of a CSV file, or the link to a Google sheet that anyone with the link can see | Every minute |

Such cells are changed in the file, not in Lucerna. A file can be up to 2 MB. When the source can't be reached, the slide keeps the last cells it had.

### Tables

The **Table** tab is there while a table is selected.

| Group | Tools |
| --- | --- |
| **Rows and columns** | Insert above, below, left and right; delete; merge and split cells |
| **Style options** | **Heading row**, **First column**, **Total row**, **Banded rows** |
| **Table design** | **Shaded**, **Tinted**, **Grid**, **Lines**, **Light**, **Plain**, and a color. **Clear formatting** makes every cell look like the design again. |
| **Cells** | Fill color; borders on all sides, outside, inside or single sides; border color and width |
| **Row and column size** | Width and height, and the same size for all |

Drag over cells to select several. Drag a line between cells to change a row or a column, or double-click it to fit the words.

## Weather

**Insert**, **Weather** asks for a town and adds a box with the weather there. There is one place for all of Lucerna. The weather is looked up every 15 minutes at Open-Meteo, in Fahrenheit or, with **Degrees Celsius**, in Celsius.
