---
title: Fix a problem
description: What to do when a screen stays black, a video stutters, there is no sound, a phone won't connect, or Lucerna Presenter won't open.
---
If you're in the middle of a service, start with the first section.

## The room sees nothing

Check these in **Present**, in this order:

1. Is **Black** on? Press <kbd>B</kbd>.
2. Is the output on? Look at the switch under its preview.
3. Is a slide live? Click one. A gold frame should mark it.
4. Does the preview at the right show the slide, but the screen in the room doesn't? Then the problem is behind the computer. Check the projector's input and the cable.
5. Does the output say **Display lost**? The computer no longer sees that display. Plug the cable in again.

## The wrong thing is on a screen

- **Your desktop shows in the room:** the output is off, or it's on another display. In **Outputs**, click **Show numbers on screens** and compare.
- **Both screens show the same:** on Windows, press <kbd>Win</kbd>+<kbd>P</kbd> and choose **Extend**.
- **The output covers Lucerna's own window:** press <kbd>Alt</kbd>+<kbd>F4</kbd> on the output to close it, then choose another display for it.
- **The stage sees whole slides, or the room sees stage words:** choose another layout for that output. Right-click its preview.

## I can't turn an output on or off

The outputs may be locked. Click the lock at the top right. If you're in a profile, it may not allow this. The button at the top right changes to full access.

## My edit doesn't show

That's on purpose: the screens keep what was there while you edit. Click **Update screens** at the top.

## A video stutters or stays black

- Close other programs that play video, and browsers with many tabs.
- If 4K video flickers or stays black, turn off **4K video** on the **Outputs** page. It counts from the next video on.
- On macOS and Linux, use 1080p. 4K isn't smooth there yet.
- Press <kbd>F9</kbd> while it plays to see, for each output, how many frames it skipped. 4K at 60 frames a second can still skip some. 1080p, or 4K at 30, is easier on the computer. **Copy** in that box is handy for a report.

## There's no sound

1. Do the meters move while it plays? If they don't, the source is muted or its fader is down.
2. If they move, open **Sound** and look at the device at the top of the **Main** strip. It may play on another one.
3. Check that the source goes to the mix you're listening to. The mixes are under **Output To**, below each fader.
4. Turn the device up in Windows and at the sound desk.

## A phone won't connect

- The phone has to be on the same network as the computer. Turn off mobile data to be sure.
- Many guest networks keep devices apart. Use another Wi-Fi.
- On Windows, the firewall may block Lucerna. Allow it on private networks.
- If it asks for a PIN, use the one in **Outputs**, **Phones and browsers**.

## A TV doesn't turn on

- Check the IP address first. If the router gave the TV a new one, Lucerna can't find it.
- If it turns off but not on, check the MAC address, and that Wake on LAN, Remote start or Fast TV start is on.
- After a power cut, some TVs need to be turned on once with the remote.

## A picture or video is missing

Lucerna plays files from where they are. If a file was moved or renamed, put it back, or choose it again. For files on another drive, connect the drive and start Lucerna again.

## A font looks different

The font isn't on this computer. Install it here too, or pick another one in the template.

## Lucerna won't open

- Give the first start a minute or two. It has more to do than later ones.
- Another copy may be open already. Look in the taskbar.
- Restart the computer and try again.

## I deleted something

Press <kbd>Ctrl</kbd>+<kbd>Z</kbd> right away. Runs of show and songs you deleted earlier are in the **Deleted** folder. [Back up, move and share](files.html) says where that is, and where older versions are.

## Report a problem

[Open an issue on GitHub](https://github.com/nilber79/lucerna-presenter/issues). Say what you did, what you expected and what happened, and which version you have. It's in the menu under the run of show's name.

If Lucerna closed by itself, add the newest file from **Crash reports**, in the app data folder. Issues are public, so leave out anything private.
