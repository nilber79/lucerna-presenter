---
title: Automate a service
description: Count down to the service, do several things with one click, and have Lucerna Presenter start things by itself on the right day.
---
These three work well together: a timer counts down, an action does several things at once, and the calendar runs an action on its own.

## Timers

Make them in **Setup**, **Timers**. There are three kinds:

- **Count down** from a length, such as 5:00
- **To a time of day**, such as 10:30, on the days you choose
- **Count up** from zero

Start a timer in the **Timers** tab in **Present**. Stage screens show every running timer. The audience only sees one when you click the screen button beside it.

## Actions

An action is a button that does several things in order.

1. In **Setup**, **Actions**, click **+** and name it, such as *Start of service*.
2. Open the **Steps** tab at the left and click what it should do. For example: turn an output on, show a presentation, fade out the music.
3. Drag the steps into order. Use **Wait** for a pause of some seconds, or **Wait for me to go on** to stop until you click.
4. Try it with **Run**.

![An action with its steps](img/action.webp)

You can run an action in many ways:

- Click it in the **Actions** tab in **Present**, or on a [phone](stage-and-phones.html).
- Put it in the run of show. Right-click the row to choose whether Next runs it.
- Give it a key in **Setup**, **Shortcuts**.
- Have a slide run it: right-click the slide and choose **Add a step**.
- Under **Runs by itself**, start it when a timer reaches zero, when a playlist or a video ends, or when Lucerna starts.

## The calendar

**Library**, **Calendar** shows your runs of show on their dates, and what Lucerna does by itself.

1. Double-click a day, or click **New event**.
2. Set the time, and whether it repeats: once, every week, every other week or every 4 weeks.
3. Under **What it does**, add an action, a playlist, a presentation, TVs and more.

> Lucerna has to be open at that time. What it missed while it was closed, it doesn't do later.

## An example: before the service

1. Make a playlist called *Welcome loop* with your announcement slides.
2. Make a timer called *Service starts*, to the time of day your service begins.
3. Make an action *Pre-service* with these steps: turn the outputs on, play the playlist, show the timer to the audience.
4. In the calendar, run *Pre-service* every Sunday, 30 minutes before the service.

Now someone only has to start the computer and open Lucerna.

## Look something up

[Actions and calendar](ref-actions.html) in the reference has every step an action can have.
