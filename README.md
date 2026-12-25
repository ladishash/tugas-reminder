# Tugas Reminder

A floating Windows widget that shows your college tasks (tugas) and reminds you before they're due. It sits in the system tray and can read your deadlines from the LMS.

<img src="docs/widget.png" width="360" alt="The widget: four tugas sorted by deadline, each with a colour for how much time is left">

## Run it
1. Download **TugasReminder.exe** from the [latest release](https://github.com/ladishash/tugas-reminder/releases/latest) and put it in a folder of its own that you'll keep. Your tasks are saved next to it.
2. Open it. The first time, it adds itself to the Start menu and to the programs that start when you sign in.

It needs Windows 10 or 11. Windows may warn about an unknown publisher, because the app isn't code-signed.

The app starts when you sign in to Windows, through a Task Scheduler task named "Tugas Reminder". You can turn that off in the tray menu under **Start with Windows**. The widget always starts in the middle of your main monitor.

Closing the widget (Alt+F4, or **Close window** on its taskbar button) only hides it to the tray. To close the app completely, use **Quit** in the tray menu.

If something goes wrong, look in `TugasReminder\data\error.log` for the details.

## Use it
- **Drag** the title area ("Tugas" and the line under it) to move the widget anywhere.
- **+** (or Ctrl+N): add a task. Fill in the name, course, deadline (pick a date on the calendar, set the time, or use the quick buttons) and notes.

  <img src="docs/add.png" width="300" alt="Adding a tugas: name, course, deadline with quick buttons, and notes">

- **Click the circle** to mark a task done.
- **Double-click** a task to edit it. **Right-click** it to open it in the LMS, edit it, mark it done or delete it.
- **Undo** (or Ctrl+Z): takes back the last tick, deletion or "Clear completed". It stays for 8 seconds.
- **⌃**: collapse the widget to just the header.
- **⋯**: settings for the LMS connection and syncing, always on top, showing completed tugas, monitor switching and starting with Windows. You can also clear completed tugas or quit the app from here.
- **—**: hide the widget to the tray. Click the tray icon to bring it back.

## Build it
You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and the C++ tools from [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/). Then run this in the project folder:

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```

It builds the interface and the app, runs the tests and makes `TugasReminder.exe`. Move the folder to where you want to keep it before you start the app, because your tasks are saved in it.

## Change it yourself
- The app is in `src-tauri\src` (Rust and [Tauri](https://tauri.app)). `main.rs` lists what each file is for.
- The widget's interface is in `ui\src` (`App.tsx` and `components\`): React with [shadcn/ui](https://ui.shadcn.com) (Nova style, dark theme), Tailwind CSS and Vite. Edge WebView2 shows it.
- To rebuild, quit the app from its tray menu, then run `build.ps1` again.
- To preview the interface in a browser with sample data, run `npm --prefix ui run dev`.
- To add more shadcn components, run `npx shadcn@latest add <name>` inside `ui`.

## Colours
The colour shows how much time is left:
- red: overdue
- orange: less than 24 hours
- yellow: less than 3 days
- green: more time than that

## Multi-monitor (default: follow focus)
- When you Alt-Tab to "Tugas Reminder", or click its taskbar button or tray icon, the widget jumps to the center of your main monitor.
- When you use an app on your main monitor, the widget moves to the top-right of your second monitor.
- When you use an app on your second monitor, the widget hides so it's out of your way. You can still find it in Alt-Tab and on the taskbar, and it comes back when you use an app on your main monitor.
- If you click the widget while it's on the second monitor (for example, to tick off a task), it stays there.
- If you unplug the second monitor, the widget comes back to the main one.
- Clicking the desktop, taskbar or Start menu doesn't move it.

The app picks the widget's position in this mode, so if you drag it, it only stays there until the next switch.

You can pick a different behaviour in the tray menu under **Monitor switching**:
- **Follow focus** (the default, described above)
- **Move off main when an app is maximized/fullscreen**
- **Only for fullscreen** (games, videos)
- **Never**

## LMS sync (CeLOE / Moodle)
Made for CeLOE, the LMS of Telkom University. For another Moodle site, replace `lms.telkomuniversity.ac.id` in `src-tauri\src`, `ui\src` and `browser-extension`. It's only tested with CeLOE.

The app can read your deadlines from the LMS by itself through Moodle's private calendar link, so you don't enter your password anywhere.

To connect:
1. In the widget's **⋯** menu (or the tray menu), choose **Connect LMS…**, then click **Open LMS export page**.
2. On the export page, choose **All events** and **Recent and next 60 days**.
3. Click **Get calendar URL**, then copy the link.
4. Paste the link into the app and click **Connect & sync**.

How syncing works:
- The app syncs every 30 minutes, and also when you click **Sync LMS now**.
- New deadlines show up as tugas tagged "LMS", and you get a notification.
- If a lecturer moves a deadline, the tugas updates. If you've edited a tugas yourself, your edits are kept.
- If you delete an LMS tugas, it won't come back.
- The LMS can't tell the app when you've submitted something, so tick it off yourself.

## Browser extension (keeps your list in step with the LMS Timeline)
The `browser-extension` folder contains a Chrome/Edge/Brave extension. It reads your LMS **Timeline**, using the login you already have in your browser. Once you submit an assignment or quiz, it disappears from the Timeline, and the app asks if you submitted it.

Install it (one time):
1. Open `chrome://extensions` (in Edge, `edge://extensions`).
2. Turn on **Developer mode** (top-right).
3. Click **Load unpacked** and choose the `browser-extension` folder. If you downloaded the app, get `browser-extension.zip` from the [latest release](https://github.com/ladishash/tugas-reminder/releases/latest) and unzip it to a folder you'll keep.
4. Pin the extension: click the puzzle-piece icon, then the pin next to it.

What it does:
- The extension syncs every 15 minutes, whenever you open any LMS page, and right after you submit something.
- When an item leaves the Timeline before its deadline, you get a notification with **Mark done** and **Open in LMS**. The app doesn't tick it by itself, because items also leave when they're only opened, marked as done or deleted on the LMS. Until you tick it, the reminders go on.
- If a deadline passes and the item drops off the Timeline, the tugas is marked **Closed on LMS**.
- New Timeline items are added automatically, including overdue ones that still accept submissions.
- If you untick a tugas that was marked closed or submitted, the extension leaves it alone from then on.
- The badge on the extension icon shows how many tugas are due within 24 hours. It's red if one is overdue, and shows **!** if you need to log in to the LMS again.
- In the popup you can see your list, tick tugas off, open each one in the LMS, click Sync, or bring up the widget.
- If you're logged out of the LMS in your browser, the widget shows a notice with a **Log in** button.
- In the widget, the **↗** on an LMS tugas (or **Open in LMS** in its right-click menu) takes you straight to that assignment.

The extension talks to the app only on your own PC (`127.0.0.1:47321`). The app refuses requests from websites.

## Reminders
You get a Windows notification 3 days, 1 day, 3 hours and 1 hour before each deadline, and again once a deadline has passed. When the app starts, you get one summary.

<img src="docs/reminder.png" width="364" alt="A Windows notification for a quiz due today, with the buttons Mark done, In 1 hour and Open in LMS">

The buttons on a reminder are **Mark done**, **In 1 hour** (to be reminded again, or **In 30 min** when less than an hour is left) and **Open in LMS**. If Windows can't show a reminder, the app tries again until it can.

## Files
- Your tasks and settings are saved in `TugasReminder\data\data.json`, with a copy in `data.backup.json`. If the file gets damaged, for example by a power cut, the app restores the copy by itself. The tray menu has **Open data folder**. The `data` folder also holds your private LMS calendar link, so don't share it.
- If you move this folder, run the app once from its new place so the sign-in task and the shortcuts update.
